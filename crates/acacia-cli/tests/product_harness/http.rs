use std::{
    io::{Read, Write},
    net::{SocketAddr, TcpStream},
    thread,
    time::{Duration, Instant},
};

use serde_json::Value;

const HTTP_REQUEST_TIMEOUT: Duration = Duration::from_secs(10);
const MAX_HTTP_RESPONSE_HEADER_BYTES: usize = 32 * 1024;
const MAX_HTTP_RESPONSE_BODY_BYTES: usize = 128 * 1024;

#[derive(Debug)]
pub(super) struct HttpResponse {
    pub(super) status: u16,
    pub(super) body: Vec<u8>,
}

impl HttpResponse {
    pub(super) fn text(&self) -> String {
        String::from_utf8_lossy(&self.body).into_owned()
    }

    pub(super) fn json(&self) -> Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|error| panic!("invalid JSON response ({error}): {}", self.text()))
    }
}

pub(super) fn wait_for_status(port: u16, path: &str, expected: u16, timeout: Duration) {
    let deadline = Instant::now() + timeout;
    let mut last = None;
    while Instant::now() < deadline {
        if let Some(response) = try_http_request(port, "GET", path, b"") {
            let status = response.status;
            last = Some(response);
            if status == expected {
                return;
            }
        }
        thread::sleep(Duration::from_millis(25));
    }
    panic!(
        "{path} did not reach HTTP {expected}; last response: {:?}",
        last.map(|response| (response.status, response.text()))
    );
}

pub(super) fn try_http_request(
    port: u16,
    method: &str,
    path: &str,
    body: &[u8],
) -> Option<HttpResponse> {
    http_request_result(port, method, path, body).ok()
}

pub(super) fn http_request(port: u16, method: &str, path: &str, body: &[u8]) -> HttpResponse {
    http_request_result(port, method, path, body)
        .unwrap_or_else(|error| panic!("HTTP {method} {path} failed: {error}"))
}

fn http_request_result(
    port: u16,
    method: &str,
    path: &str,
    body: &[u8],
) -> Result<HttpResponse, String> {
    let deadline = Instant::now()
        .checked_add(HTTP_REQUEST_TIMEOUT)
        .ok_or_else(|| "HTTP request deadline overflowed".to_string())?;
    let address = SocketAddr::from(([127, 0, 0, 1], port));
    let mut stream =
        TcpStream::connect_timeout(&address, remaining_http_time(deadline, "connect")?)
            .map_err(|error| format!("connect http://{address}{path}: {error}"))?;
    let headers = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1\r\nConnection: close\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    write_http_bytes(&mut stream, headers.as_bytes(), deadline, "request headers")?;
    write_http_bytes(&mut stream, body, deadline, "request body")?;
    read_http_response(&mut stream, deadline)
}

fn remaining_http_time(deadline: Instant, operation: &str) -> Result<Duration, String> {
    deadline
        .checked_duration_since(Instant::now())
        .filter(|remaining| !remaining.is_zero())
        .ok_or_else(|| format!("HTTP {operation} exceeded {HTTP_REQUEST_TIMEOUT:?}"))
}

fn write_http_bytes(
    stream: &mut TcpStream,
    mut bytes: &[u8],
    deadline: Instant,
    operation: &str,
) -> Result<(), String> {
    while !bytes.is_empty() {
        stream
            .set_write_timeout(Some(remaining_http_time(deadline, operation)?))
            .map_err(|error| format!("set HTTP write timeout: {error}"))?;
        let written = stream
            .write(bytes)
            .map_err(|error| format!("write HTTP {operation}: {error}"))?;
        if written == 0 {
            return Err(format!("write HTTP {operation}: connection closed"));
        }
        bytes = &bytes[written..];
    }
    Ok(())
}

fn read_http_response(stream: &mut TcpStream, deadline: Instant) -> Result<HttpResponse, String> {
    let mut bytes = Vec::with_capacity(4 * 1024);
    let mut buffer = [0_u8; 8 * 1024];
    let header_end = loop {
        if let Some(split) = bytes.windows(4).position(|window| window == b"\r\n\r\n") {
            break split + 4;
        }
        if bytes.len() > MAX_HTTP_RESPONSE_HEADER_BYTES {
            return Err(format!(
                "HTTP response headers exceed {MAX_HTTP_RESPONSE_HEADER_BYTES} bytes"
            ));
        }
        let read = read_http_bytes(stream, &mut buffer, deadline)?;
        if read == 0 {
            return Err("HTTP response ended before its headers completed".to_string());
        }
        bytes.extend_from_slice(&buffer[..read]);
    };
    if header_end - 4 > MAX_HTTP_RESPONSE_HEADER_BYTES {
        return Err(format!(
            "HTTP response headers exceed {MAX_HTTP_RESPONSE_HEADER_BYTES} bytes"
        ));
    }

    let (status, content_length) = parse_http_response_head(&bytes[..header_end - 4])?;
    if content_length > MAX_HTTP_RESPONSE_BODY_BYTES {
        return Err(format!(
            "HTTP response body length {content_length} exceeds {MAX_HTTP_RESPONSE_BODY_BYTES} bytes"
        ));
    }
    let response_end = header_end
        .checked_add(content_length)
        .ok_or_else(|| "HTTP response length overflowed".to_string())?;
    if bytes.len() > response_end {
        return Err("HTTP response contained bytes beyond its Content-Length".to_string());
    }
    while bytes.len() < response_end {
        let remaining = response_end - bytes.len();
        let chunk_len = remaining.min(buffer.len());
        let read = read_http_bytes(stream, &mut buffer[..chunk_len], deadline)?;
        if read == 0 {
            return Err(format!(
                "HTTP response ended after {} of {content_length} body bytes",
                bytes.len() - header_end
            ));
        }
        bytes.extend_from_slice(&buffer[..read]);
    }
    Ok(HttpResponse {
        status,
        body: bytes[header_end..response_end].to_vec(),
    })
}

fn read_http_bytes(
    stream: &mut TcpStream,
    buffer: &mut [u8],
    deadline: Instant,
) -> Result<usize, String> {
    stream
        .set_read_timeout(Some(remaining_http_time(deadline, "response read")?))
        .map_err(|error| format!("set HTTP read timeout: {error}"))?;
    stream
        .read(buffer)
        .map_err(|error| format!("read HTTP response: {error}"))
}

fn parse_http_response_head(headers: &[u8]) -> Result<(u16, usize), String> {
    let headers = std::str::from_utf8(headers)
        .map_err(|error| format!("HTTP response headers are not UTF-8: {error}"))?;
    let mut lines = headers.split("\r\n");
    let status_line = lines
        .next()
        .ok_or_else(|| "HTTP response status line is missing".to_string())?;
    let mut status_fields = status_line.split_ascii_whitespace();
    let protocol = status_fields
        .next()
        .ok_or_else(|| format!("malformed HTTP status: {status_line}"))?;
    if protocol != "HTTP/1.1" {
        return Err(format!("unsupported HTTP response protocol: {protocol}"));
    }
    let status = status_fields
        .next()
        .and_then(|value| value.parse::<u16>().ok())
        .ok_or_else(|| format!("malformed HTTP status: {status_line}"))?;

    let mut content_length = None;
    for line in lines {
        let (name, value) = line
            .split_once(':')
            .ok_or_else(|| format!("malformed HTTP response header: {line}"))?;
        let value = value.trim();
        if name.eq_ignore_ascii_case("transfer-encoding") {
            return Err("chunked HTTP responses are not accepted by this harness".to_string());
        }
        if name.eq_ignore_ascii_case("content-length") {
            if content_length.is_some() {
                return Err("HTTP response contains duplicate Content-Length headers".to_string());
            }
            content_length = Some(
                value
                    .parse::<usize>()
                    .map_err(|error| format!("invalid HTTP Content-Length {value:?}: {error}"))?,
            );
        }
    }
    let content_length = content_length
        .ok_or_else(|| "HTTP response is missing Content-Length framing".to_string())?;
    Ok((status, content_length))
}

pub(super) fn metric_value(metrics: &str, name: &str) -> u64 {
    metrics
        .lines()
        .find_map(|line| {
            let mut fields = line.split_ascii_whitespace();
            (fields.next() == Some(name))
                .then(|| fields.next()?.parse::<u64>().ok())
                .flatten()
        })
        .unwrap_or_else(|| panic!("metric {name:?} missing from:\n{metrics}"))
}
