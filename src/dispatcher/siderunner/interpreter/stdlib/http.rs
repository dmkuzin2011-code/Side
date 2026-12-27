use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio::time::timeout;

use super::net::ConnectionHandle;
use super::runtime::block_on;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedRequest {
    pub method: String,
    pub path: String,
    pub version: String,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ClientResponse {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    pub body: String,
}

fn split_message(text: &str) -> Option<(&str, &str)> {
    text.split_once("\r\n\r\n")
        .or_else(|| text.split_once("\n\n"))
}

fn parse_headers(lines: &[&str]) -> Vec<(String, String)> {
    lines
        .iter()
        .filter_map(|line| line.split_once(':'))
        .map(|(name, value)| (name.trim().to_ascii_lowercase(), value.trim().to_string()))
        .collect()
}

/// Parses an HTTP request: request line, headers (names lowercased) and body
pub fn parse_request(text: &str) -> Result<ParsedRequest, String> {
    let (head, body) = split_message(text).unwrap_or((text, ""));
    let mut lines = head.lines();
    let start = lines.next().unwrap_or("").trim();
    let mut parts = start.split_whitespace();
    let (Some(method), Some(path)) = (parts.next(), parts.next()) else {
        return Err(format!("invalid HTTP request line `{start}`"));
    };
    let version = parts.next().unwrap_or("HTTP/1.1").to_string();
    Ok(ParsedRequest {
        method: method.to_string(),
        path: path.to_string(),
        version,
        headers: parse_headers(&lines.collect::<Vec<_>>()),
        body: body.to_string(),
    })
}

/// Reads a whole HTTP request from a connection: headers, then a `Content-Length` body.
/// Returns `None` when the peer closes the connection before sending headers.
pub fn read_request(connection: &mut ConnectionHandle) -> Result<Option<ParsedRequest>, String> {
    let Some(head) = connection.read_until("\r\n\r\n")? else {
        return Ok(None);
    };
    let mut request = parse_request(&head)?;
    let length = request
        .headers
        .iter()
        .find(|(name, _)| name == "content-length")
        .and_then(|(_, value)| value.trim().parse::<usize>().ok())
        .unwrap_or(0);
    if length > 0 {
        request.body = connection.read_exact(length)?;
    }
    Ok(Some(request))
}

/// Parses an HTTP response: status code, headers (names lowercased) and body
pub fn parse_response(text: &str) -> Result<ClientResponse, String> {
    let (head, body) = split_message(text).unwrap_or((text, ""));
    let mut lines = head.lines();
    let start = lines.next().unwrap_or("").trim();
    let status = start
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse::<u16>().ok())
        .ok_or_else(|| format!("invalid HTTP status line `{start}`"))?;
    Ok(ClientResponse {
        status,
        headers: parse_headers(&lines.collect::<Vec<_>>()),
        body: body.to_string(),
    })
}

fn reason_phrase(status: u16) -> &'static str {
    match status {
        200 => "OK",
        201 => "Created",
        204 => "No Content",
        301 => "Moved Permanently",
        302 => "Found",
        304 => "Not Modified",
        400 => "Bad Request",
        401 => "Unauthorized",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        409 => "Conflict",
        500 => "Internal Server Error",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "Unknown",
    }
}

/// Builds a complete HTTP/1.1 response with `Content-Length` and `Connection: close`
pub fn build_response(status: u16, body: &str, content_type: &str) -> String {
    let content_type = if content_type.trim().is_empty() {
        "text/plain; charset=utf-8"
    } else {
        content_type.trim()
    };
    format!(
        "HTTP/1.1 {status} {}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        reason_phrase(status),
        body.len()
    )
}

fn parse_http_url(url: &str) -> Result<(String, String, String), String> {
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
    Ok((addr, host_port.to_string(), path.to_string()))
}

/// Plain HTTP GET returning the response body. Only `http://` is supported.
///
/// The URL is owned (`String`) and the function captures nothing from the
/// interpreter, so the returned future is `'static + Send` and can be spawned
/// on the runtime as an independent task.
async fn http_get(url: String) -> Result<String, String> {
    let (addr, host_port, path) = parse_http_url(&url)?;
    let mut stream = TcpStream::connect(&addr)
        .await
        .map_err(|e| format!("connect {addr}: {e}"))?;
    let request = format!("GET {path} HTTP/1.1\r\nHost: {host_port}\r\nConnection: close\r\n\r\n");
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
    let response = parse_response(&text)?;
    if response.status != 200 {
        return Err(format!("HTTP status {}", response.status));
    }
    Ok(response.body)
}

/// `async::fetch(url)` — one async request executed on the shared runtime
pub fn fetch(url: &str) -> Result<String, String> {
    block_on(http_get(url.to_string()))
}

/// `async::fetch_all(urls)` — all requests run concurrently as `'static` tasks,
/// results keep the order of the input list
pub fn fetch_all(urls: Vec<String>) -> Vec<Result<String, String>> {
    block_on(async move {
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

async fn run_request(
    method: String,
    url: String,
    headers: Vec<(String, String)>,
    body: Option<String>,
) -> Result<ClientResponse, String> {
    let (addr, host_port, path) = parse_http_url(&url)?;
    let mut stream = TcpStream::connect(&addr)
        .await
        .map_err(|e| format!("connect {addr}: {e}"))?;

    let mut request =
        format!("{method} {path} HTTP/1.1\r\nHost: {host_port}\r\nConnection: close\r\n");
    for (name, value) in &headers {
        request.push_str(&format!("{name}: {value}\r\n"));
    }
    if let Some(body) = &body {
        request.push_str(&format!("Content-Length: {}\r\n", body.len()));
    }
    request.push_str("\r\n");
    if let Some(body) = &body {
        request.push_str(body);
    }

    stream
        .write_all(request.as_bytes())
        .await
        .map_err(|e| format!("write request: {e}"))?;
    let mut response = Vec::new();
    stream
        .read_to_end(&mut response)
        .await
        .map_err(|e| format!("read response: {e}"))?;
    parse_response(&String::from_utf8_lossy(&response))
}

async fn http_request(
    method: String,
    url: String,
    headers: Vec<(String, String)>,
    body: Option<String>,
    timeout_ms: Option<u64>,
) -> Result<ClientResponse, String> {
    let exchange = run_request(method, url, headers, body);
    match timeout_ms {
        Some(ms) => timeout(Duration::from_millis(ms), exchange)
            .await
            .map_err(|_| format!("request timed out after {ms} ms"))?,
        None => exchange.await,
    }
}

/// `http::request(method, url[, headers, body, timeout_ms])` — a complete HTTP round-trip
pub fn request(
    method: &str,
    url: &str,
    headers: Vec<(String, String)>,
    body: Option<String>,
    timeout_ms: Option<u64>,
) -> Result<ClientResponse, String> {
    block_on(http_request(
        method.to_string(),
        url.to_string(),
        headers,
        body,
        timeout_ms,
    ))
}
