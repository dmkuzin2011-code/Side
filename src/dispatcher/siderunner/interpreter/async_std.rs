use std::sync::LazyLock;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::runtime::Runtime;

static RUNTIME: LazyLock<Runtime> =
    LazyLock::new(|| Runtime::new().expect("failed to start the tokio runtime"));

/// Plain HTTP GET returning the response body. Only `http://` is supported.
///
/// The URL is owned (`String`) and the function captures nothing from the
/// interpreter, so the returned future is `'static + Send` and can be spawned
/// on the runtime as an independent task.
async fn http_get(url: String) -> Result<String, String> {
    let rest = url
        .strip_prefix("http://")
        .ok_or_else(|| format!("only http:// is supported, got `{url}`"))?;
    let (host_port, path) = match rest.find('/') {
        Some(index) => (&rest[..index], &rest[index..]),
        None => (rest, "/"),
    };
    if host_port.is_empty() {
        return Err(format!("missing host in `{url}`"));
    }
    let addr = if host_port.contains(':') {
        host_port.to_string()
    } else {
        format!("{host_port}:80")
    };

    let mut stream = TcpStream::connect(&addr)
        .await
        .map_err(|e| format!("connect {addr}: {e}"))?;
    let request =
        format!("GET {path} HTTP/1.1\r\nHost: {host_port}\r\nConnection: close\r\n\r\n");
    stream
        .write_all(request.as_bytes())
        .await
        .map_err(|e| format!("write request: {e}"))?;

    let mut response = Vec::new();
    stream
        .read_to_end(&mut response)
        .await
        .map_err(|e| format!("read response: {e}"))?;

    let text = String::from_utf8_lossy(&response);
    let Some((head, body)) = text.split_once("\r\n\r\n") else {
        return Err("invalid HTTP response".into());
    };
    let status = head
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("");
    if status != "200" {
        return Err(format!("HTTP status {status}"));
    }
    Ok(body.to_string())
}

/// `async::fetch(url)` — one async request executed on the shared runtime
pub fn fetch(url: &str) -> Result<String, String> {
    RUNTIME.block_on(http_get(url.to_string()))
}

/// `async::fetch_all(urls)` — all requests run concurrently as `'static` tasks,
/// results keep the order of the input list
pub fn fetch_all(urls: Vec<String>) -> Vec<Result<String, String>> {
    RUNTIME.block_on(async move {
        let handles: Vec<_> = urls
            .into_iter()
            .map(|url| tokio::spawn(http_get(url)))
            .collect();
        let mut results = Vec::with_capacity(handles.len());
        for handle in handles {
            let result = handle
                .await
                .unwrap_or_else(|e| Err(format!("task failed: {e}")));
            results.push(result);
        }
        results
    })
}
