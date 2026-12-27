use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::time::timeout;

use super::runtime::block_on;

#[derive(Debug)]
pub struct ListenerHandle {
    listener: Option<TcpListener>,
    pub local_addr: String,
}

#[derive(Debug)]
pub struct ConnectionHandle {
    stream: Option<TcpStream>,
    /// Bytes already read from the socket but not consumed by a `read_until`
    buffered: Vec<u8>,
    /// Read/write timeout in milliseconds; `None` waits forever
    timeout_ms: Option<u64>,
    pub peer_addr: String,
    pub local_addr: String,
}

const DEFAULT_CONNECT_TIMEOUT_MS: u64 = 10_000;

fn decode(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).into_owned()
}

/// `net::listen(addr)` — binds a TCP listener and blocks until it is ready
pub fn listen(addr: &str) -> Result<ListenerHandle, String> {
    block_on(async {
        let listener = TcpListener::bind(addr)
            .await
            .map_err(|e| format!("bind {addr}: {e}"))?;
        let local_addr = listener
            .local_addr()
            .map_err(|e| format!("local_addr: {e}"))?
            .to_string();
        Ok(ListenerHandle {
            listener: Some(listener),
            local_addr,
        })
    })
}

/// `net::connect(addr)` — opens an outgoing TCP connection
pub fn connect(addr: &str) -> Result<ConnectionHandle, String> {
    block_on(async {
        let stream = timeout(
            Duration::from_millis(DEFAULT_CONNECT_TIMEOUT_MS),
            TcpStream::connect(addr),
        )
        .await
        .map_err(|_| format!("connect {addr}: timed out"))?
        .map_err(|e| format!("connect {addr}: {e}"))?;
        ConnectionHandle::from_stream(stream)
    })
}

impl ListenerHandle {
    /// Blocks until a client connects
    pub fn accept(&self) -> Result<ConnectionHandle, String> {
        let Some(listener) = self.listener.as_ref() else {
            return Err("listener is closed".into());
        };
        let (stream, _peer) = block_on(listener.accept()).map_err(|e| format!("accept: {e}"))?;
        ConnectionHandle::from_stream(stream)
    }

    /// Waits up to `timeout_ms` for a client; returns `None` when nobody connected
    pub fn accept_timeout(&self, timeout_ms: u64) -> Result<Option<ConnectionHandle>, String> {
        let Some(listener) = self.listener.as_ref() else {
            return Err("listener is closed".into());
        };
        block_on(async {
            match timeout(Duration::from_millis(timeout_ms), listener.accept()).await {
                Ok(accepted) => {
                    let (stream, _peer) = accepted.map_err(|e| format!("accept: {e}"))?;
                    ConnectionHandle::from_stream(stream).map(Some)
                }
                Err(_) => Ok(None),
            }
        })
    }

    pub fn close(&mut self) {
        self.listener = None;
    }
}

impl ConnectionHandle {
    fn from_stream(stream: TcpStream) -> Result<Self, String> {
        let peer_addr = stream
            .peer_addr()
            .map_err(|e| format!("peer_addr: {e}"))?
            .to_string();
        let local_addr = stream
            .local_addr()
            .map_err(|e| format!("local_addr: {e}"))?
            .to_string();
        Ok(Self {
            stream: Some(stream),
            buffered: Vec::new(),
            timeout_ms: None,
            peer_addr,
            local_addr,
        })
    }

    fn stream_mut(&mut self) -> Result<&mut TcpStream, String> {
        self.stream
            .as_mut()
            .ok_or_else(|| "connection is closed".to_string())
    }

    /// Reads the next chunk of bytes (at most 8192) into the buffer.
    /// Returns `false` on EOF.
    fn fill(&mut self) -> Result<bool, String> {
        let timeout_ms = self.timeout_ms;
        let stream = self.stream_mut()?;
        let chunk = block_on(async {
            let mut buffer = vec![0u8; 8192];
            let read = timeout_io(timeout_ms, stream.read(&mut buffer)).await?;
            let read = read.map_err(|e| format!("read: {e}"))?;
            buffer.truncate(read);
            Ok::<_, String>(buffer)
        })?;
        let eof = chunk.is_empty();
        self.buffered.extend_from_slice(&chunk);
        Ok(!eof)
    }

    pub fn set_timeout(&mut self, timeout_ms: u64) {
        self.timeout_ms = if timeout_ms == 0 {
            None
        } else {
            Some(timeout_ms)
        };
    }

    /// Reads the next chunk of bytes available on the connection as UTF-8 text.
    /// Returns an empty string when the peer closed the connection.
    pub fn read(&mut self) -> Result<String, String> {
        if !self.buffered.is_empty() {
            return Ok(decode(&std::mem::take(&mut self.buffered)));
        }
        self.stream_mut()?;
        if !self.fill()? {
            return Ok(String::new());
        }
        Ok(decode(&std::mem::take(&mut self.buffered)))
    }

    /// Reads until `marker` is found and returns everything through it (marker included).
    /// Returns `None` when the connection ends before the marker arrives.
    pub fn read_until(&mut self, marker: &str) -> Result<Option<String>, String> {
        if marker.is_empty() {
            return Err("read_until marker must not be empty".into());
        }
        self.stream_mut()?;
        loop {
            if let Some(position) = find_bytes(&self.buffered, marker.as_bytes()) {
                let end = position + marker.len();
                let tail = self.buffered.split_off(end);
                let matched = std::mem::replace(&mut self.buffered, tail);
                return Ok(Some(decode(&matched)));
            }
            if !self.fill()? {
                return Ok(None);
            }
        }
    }

    /// Reads one line terminated by `\n`; the line ending is stripped.
    /// Returns `None` when the connection is closed before a full line arrives.
    pub fn read_line(&mut self) -> Result<Option<String>, String> {
        Ok(self
            .read_until("\n")?
            .map(|line| line.trim_end_matches(['\r', '\n']).to_string()))
    }

    /// Reads everything left on the connection until the peer closes it
    pub fn read_to_end(&mut self) -> Result<String, String> {
        self.stream_mut()?;
        while self.fill()? {}
        Ok(decode(&std::mem::take(&mut self.buffered)))
    }

    /// Reads exactly `len` bytes as UTF-8 text, using already buffered bytes first
    pub fn read_exact(&mut self, len: usize) -> Result<String, String> {
        self.stream_mut()?;
        while self.buffered.len() < len {
            if !self.fill()? {
                return Err(format!(
                    "connection closed after {} of {len} bytes",
                    self.buffered.len()
                ));
            }
        }
        let tail = self.buffered.split_off(len);
        let taken = std::mem::replace(&mut self.buffered, tail);
        Ok(decode(&taken))
    }

    /// Non-blocking read: `None` when no data is available yet,
    /// `Some("")` on EOF, otherwise the available bytes as text
    pub fn try_read(&mut self) -> Result<Option<String>, String> {
        if !self.buffered.is_empty() {
            return Ok(Some(decode(&std::mem::take(&mut self.buffered))));
        }
        let stream = self.stream_mut()?;
        let mut buffer = vec![0u8; 8192];
        match stream.try_read(&mut buffer) {
            Ok(0) => Ok(Some(String::new())),
            Ok(read) => {
                buffer.truncate(read);
                Ok(Some(decode(&buffer)))
            }
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => Ok(None),
            Err(error) => Err(format!("read: {error}")),
        }
    }

    pub fn write(&mut self, text: &str) -> Result<(), String> {
        let timeout_ms = self.timeout_ms;
        let stream = self.stream_mut()?;
        block_on(async {
            timeout_io(timeout_ms, stream.write_all(text.as_bytes()))
                .await?
                .map_err(|e| format!("write: {e}"))
        })
    }

    pub fn close(&mut self) {
        self.stream = None;
        self.buffered.clear();
    }
}

async fn timeout_io<F, T>(timeout_ms: Option<u64>, future: F) -> Result<T, String>
where
    F: std::future::Future<Output = T>,
{
    match timeout_ms {
        Some(ms) => match timeout(Duration::from_millis(ms), future).await {
            Ok(value) => Ok(value),
            Err(_) => Err(format!("operation timed out after {ms} ms")),
        },
        None => Ok(future.await),
    }
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}
