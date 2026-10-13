use std::{
    io::{BufRead, BufReader, Read, Write},
    net::{Ipv4Addr, Shutdown, TcpListener, TcpStream},
    path::{Component, Path, PathBuf},
    thread::JoinHandle,
};

use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};

fn error(error: impl std::fmt::Display) -> String {
    error.to_string()
}

const MAX_BYTES: usize = 16 * 1024 * 1024;

pub(super) struct BrowserServer {
    canceled: Arc<AtomicBool>,
    control: TcpStream,
    connection: Arc<Mutex<Option<TcpStream>>>,
    thread: Option<JoinHandle<Result<(), String>>>,
}

impl BrowserServer {
    pub(super) fn start(root: &Path) -> Result<(Self, TcpStream, String), String> {
        let root = root.canonicalize().map_err(error)?;
        if !root.join("index.html").is_file() {
            return Err("browser test bundle has no index.html".into());
        }
        let control_listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(error)?;
        let client =
            TcpStream::connect(control_listener.local_addr().map_err(error)?).map_err(error)?;
        let (control, _) = control_listener.accept().map_err(error)?;
        let handle = control.try_clone().map_err(error)?;
        let http = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).map_err(error)?;
        let url = format!("http://{}/", http.local_addr().map_err(error)?);
        http.set_nonblocking(true).map_err(error)?;
        control
            .set_read_timeout(Some(Duration::from_millis(200)))
            .map_err(error)?;
        control
            .set_write_timeout(Some(Duration::from_secs(1)))
            .map_err(error)?;
        let canceled = Arc::new(AtomicBool::new(false));
        let signal = Arc::clone(&canceled);
        let connection = Arc::new(Mutex::new(None));
        let active = Arc::clone(&connection);
        let thread = std::thread::spawn(move || serve(http, control, root, signal, active));
        Ok((
            Self {
                canceled,
                control: handle,
                connection,
                thread: Some(thread),
            },
            client,
            url,
        ))
    }

    pub(super) fn close(&mut self) -> Result<(), String> {
        self.canceled.store(true, Ordering::Release);
        let _ = self.control.shutdown(Shutdown::Both);
        if let Some(stream) = self.connection.lock().map_err(error)?.as_ref() {
            let _ = stream.shutdown(Shutdown::Both);
        }
        if let Some(thread) = self.thread.take() {
            thread
                .join()
                .map_err(|_| "browser bridge thread panicked".to_owned())??;
        }
        Ok(())
    }
}
impl Drop for BrowserServer {
    fn drop(&mut self) {
        let _ = self.close();
    }
}

fn serve(
    listener: TcpListener,
    control: TcpStream,
    root: PathBuf,
    canceled: Arc<AtomicBool>,
    connection: Arc<Mutex<Option<TcpStream>>>,
) -> Result<(), String> {
    let mut requests = BufReader::new(control.try_clone().map_err(error)?);
    let mut answers = control;
    let mut pending = Vec::new();
    while !canceled.load(Ordering::Acquire) {
        let (mut stream, _) = match listener.accept() {
            Ok(pair) => pair,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(5));
                continue;
            }
            Err(error) => return Err(error.to_string()),
        };
        stream.set_nonblocking(false).map_err(error)?;
        stream
            .set_read_timeout(Some(Duration::from_secs(1)))
            .map_err(error)?;
        stream
            .set_write_timeout(Some(Duration::from_secs(1)))
            .map_err(error)?;
        {
            let mut active = connection.lock().map_err(error)?;
            *active = Some(stream.try_clone().map_err(error)?);
        }
        if canceled.load(Ordering::Acquire) {
            break;
        }
        let request = read_request(&stream);
        // A reply that cannot be written fails only its own connection: Chrome
        // closes sockets it opened ahead and never used, and its next request
        // comes on a new connection.
        let _ = match request {
            Ok(request) if request.path == "/__acacia_test/next" && request.method == "GET" => {
                match next_frame(&mut requests, &mut pending) {
                    Ok(Some(frame)) => response(&mut stream, 200, "application/json", &frame),
                    Ok(None) => response(&mut stream, 204, "text/plain", &[]),
                    Err(error) if canceled.load(Ordering::Acquire) => {
                        let _ = error;
                        break;
                    }
                    Err(error) => return Err(error),
                }
            }
            Ok(request) if request.path == "/__acacia_test/answer" && request.method == "POST" => {
                answers
                    .write_all(&request.body)
                    .and_then(|_| answers.write_all(b"\n"))
                    .and_then(|_| answers.flush())
                    .map_err(error)?;
                response(&mut stream, 204, "text/plain", &[])
            }
            Ok(request)
                if request.path == "/__acacia_test/bridge.js" && request.method == "GET" =>
            {
                response(&mut stream, 200, "text/javascript", BRIDGE.as_bytes())
            }
            Ok(request) if matches!(request.method.as_str(), "GET" | "HEAD") => {
                let head = request.method == "HEAD";
                match asset(&root, &request.path) {
                    Ok((mime, bytes)) => asset_response(&mut stream, 200, mime, &bytes, head),
                    Err(_) => {
                        asset_response(&mut stream, 404, "text/plain", b"asset not found", head)
                    }
                }
            }
            _ => response(
                &mut stream,
                400,
                "text/plain",
                b"invalid test bridge request",
            ),
        };
        connection.lock().map_err(error)?.take();
    }
    Ok(())
}

struct Request {
    method: String,
    path: String,
    body: Vec<u8>,
}
fn read_request(stream: &TcpStream) -> Result<Request, String> {
    let mut reader = BufReader::new(stream);
    let mut headers = Vec::new();
    loop {
        let previous = headers.len();
        reader
            .by_ref()
            .take(16 * 1024 + 1 - previous as u64)
            .read_until(b'\n', &mut headers)
            .map_err(error)?;
        if headers.len() > 16 * 1024 || headers.len() == previous {
            return Err("invalid HTTP request headers".into());
        }
        if headers[previous..] == *b"\r\n" {
            break;
        }
    }
    let text = std::str::from_utf8(&headers).map_err(error)?;
    let mut lines = text.lines();
    let mut first = lines
        .next()
        .ok_or("missing HTTP request line")?
        .split_whitespace();
    let method = first.next().ok_or("missing HTTP method")?.to_owned();
    let path = first.next().ok_or("missing HTTP path")?.to_owned();
    let mut length = 0;
    for line in lines {
        if let Some((key, value)) = line.split_once(':') {
            if key.eq_ignore_ascii_case("content-length") {
                length = value.trim().parse::<usize>().map_err(error)?;
            }
        }
    }
    if length > MAX_BYTES {
        return Err("browser response exceeds 16 MiB".into());
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).map_err(error)?;
    Ok(Request { method, path, body })
}

fn next_frame(
    reader: &mut BufReader<TcpStream>,
    pending: &mut Vec<u8>,
) -> Result<Option<Vec<u8>>, String> {
    loop {
        let available = match reader.fill_buf() {
            Ok(bytes) => bytes,
            Err(error)
                if matches!(
                    error.kind(),
                    std::io::ErrorKind::WouldBlock | std::io::ErrorKind::TimedOut
                ) =>
            {
                return Ok(None)
            }
            Err(error) => return Err(error.to_string()),
        };
        if available.is_empty() {
            return Err("browser test control channel closed".into());
        }
        let complete = available.iter().position(|byte| *byte == b'\n');
        let count = complete.map_or(available.len(), |index| index + 1);
        if pending.len().saturating_add(count) > MAX_BYTES {
            return Err("browser test request exceeds 16 MiB".into());
        }
        pending.extend_from_slice(&available[..count]);
        reader.consume(count);
        if complete.is_some() {
            return Ok(Some(std::mem::take(pending)));
        }
    }
}

fn response(stream: &mut TcpStream, status: u16, mime: &str, bytes: &[u8]) -> Result<(), String> {
    asset_response(stream, status, mime, bytes, false)
}

fn asset_response(
    stream: &mut TcpStream,
    status: u16,
    mime: &str,
    bytes: &[u8],
    head: bool,
) -> Result<(), String> {
    write!(stream, "HTTP/1.1 {status} response\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\nCache-Control: no-store\r\nCross-Origin-Opener-Policy: same-origin\r\nCross-Origin-Embedder-Policy: require-corp\r\n\r\n", bytes.len()).map_err(error)?;
    if head {
        Ok(())
    } else {
        stream.write_all(bytes).map_err(error)
    }
}

fn asset(root: &Path, request: &str) -> Result<(&'static str, Vec<u8>), String> {
    let path = request.split('?').next().unwrap_or(request);
    let path = percent_decode(path)?;
    let relative = if path == "/" {
        Path::new("index.html")
    } else {
        Path::new(path.trim_start_matches('/'))
    };
    if relative
        .components()
        .any(|part| !matches!(part, Component::Normal(_)))
    {
        return Err("asset path escapes bundle".into());
    }
    let path = root.join(relative).canonicalize().map_err(error)?;
    if !path.starts_with(root) {
        return Err("asset path escapes bundle".into());
    }
    let mut bytes = std::fs::read(&path).map_err(error)?;
    let mime = match path.extension().and_then(|extension| extension.to_str()) {
        Some("html") => "text/html",
        Some("js" | "mjs") => "text/javascript",
        Some("wasm") => "application/wasm",
        Some("json") => "application/json",
        Some("css") => "text/css",
        Some("png") => "image/png",
        _ => "application/octet-stream",
    };
    if relative == Path::new("index.html") {
        bytes.extend_from_slice(
            b"<script type=\"module\" src=\"/__acacia_test/bridge.js\"></script>",
        );
    }
    Ok((mime, bytes))
}

fn percent_decode(value: &str) -> Result<String, String> {
    let mut result = Vec::new();
    let mut bytes = value.as_bytes().iter().copied();
    while let Some(byte) = bytes.next() {
        if byte == b'%' {
            let high = bytes
                .next()
                .and_then(|byte| (byte as char).to_digit(16))
                .ok_or("invalid URL escape")?;
            let low = bytes
                .next()
                .and_then(|byte| (byte as char).to_digit(16))
                .ok_or("invalid URL escape")?;
            result.push((high * 16 + low) as u8);
        } else {
            result.push(byte);
        }
    }
    String::from_utf8(result).map_err(error)
}

const BRIDGE: &str = r#"
let failure;
let rejectPending;
function fail(message) {
    failure ??= String(message);
    rejectPending?.(new Error(failure));
}
globalThis.__acaciaTestPanic = fail;
globalThis.addEventListener('error', event => fail(event.error ?? event.message));
globalThis.addEventListener('unhandledrejection', event => fail(event.reason));

async function exchange(request) {
    while (typeof globalThis.__acaciaTestExchange !== 'function') {
        const error = document.querySelector('#acacia-error');
        if (error && error.textContent.trim()) throw new Error(error.textContent);
        await new Promise(resolve => setTimeout(resolve, 20));
    }
    return globalThis.__acaciaTestExchange(request);
}

for (;;) {
    const next = await fetch('/__acacia_test/next');
    if (next.status === 204) continue;
    const request = await next.text();
    const envelope = JSON.parse(request);
    let response;
    try {
        if (failure) throw new Error(failure);
        const failed = new Promise((_, reject) => { rejectPending = reject; });
        response = await Promise.race([failed, exchange(request)]);
    }
    catch (error) { response = JSON.stringify({id:envelope.id,response:{Invalid:String(error)}}); }
    finally { rejectPending = undefined; }
    await fetch('/__acacia_test/answer', {method:'POST', body:response});
    if (envelope.request === 'Shutdown') break;
}
"#;

#[cfg(test)]
mod tests {
    use super::*;

    fn http(address: &str, method: &str, path: &str, body: &[u8]) -> Vec<u8> {
        let mut stream = TcpStream::connect(address).unwrap();
        stream
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        write!(
            stream,
            "{method} {path} HTTP/1.1\r\nHost: {address}\r\nContent-Length: {}\r\n\r\n",
            body.len()
        )
        .unwrap();
        stream.write_all(body).unwrap();
        let mut response = Vec::new();
        stream.read_to_end(&mut response).unwrap();
        response
    }

    #[test]
    fn shutdown_interrupts_an_incomplete_http_request() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("index.html"), "<canvas></canvas>").unwrap();
        let (mut server, _control, url) = BrowserServer::start(root.path()).unwrap();
        let address = url.trim_start_matches("http://").trim_end_matches('/');
        let mut client = TcpStream::connect(address).unwrap();
        client.write_all(b"GET / HTTP/1.1\r\nHost:").unwrap();
        let deadline = std::time::Instant::now() + Duration::from_secs(2);
        loop {
            let accepted = server.connection.lock().unwrap().is_some();
            if accepted {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "server did not retain the incomplete request; shutdown result: {:?}",
                server.close()
            );
            std::thread::sleep(Duration::from_millis(5));
        }
        let started = std::time::Instant::now();
        server.close().unwrap();
        assert!(started.elapsed() < Duration::from_millis(500));
    }

    #[test]
    fn managed_runtime_probe_returns_get_headers_without_a_body() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("index.html"), "<canvas></canvas>").unwrap();
        std::fs::create_dir(root.path().join("scripts")).unwrap();
        std::fs::write(
            root.path().join("scripts/dotnet.boot.js"),
            "export default {};",
        )
        .unwrap();
        let (mut server, _control, url) = BrowserServer::start(root.path()).unwrap();
        let address = url.trim_start_matches("http://").trim_end_matches('/');
        for path in ["/scripts/dotnet.boot.js?v=123", "/scripts/missing.js"] {
            let get = String::from_utf8(http(address, "GET", path, &[])).unwrap();
            let head = String::from_utf8(http(address, "HEAD", path, &[])).unwrap();
            let (headers, _) = get.split_once("\r\n\r\n").unwrap();
            assert_eq!(head, format!("{headers}\r\n\r\n"));
        }
        server.close().unwrap();
    }

    #[test]
    fn browser_bridge_serves_isolated_assets_and_roundtrips_worker_frames() {
        let root = tempfile::tempdir().unwrap();
        std::fs::write(root.path().join("index.html"), "<canvas></canvas>").unwrap();
        let (mut server, mut control, url) = BrowserServer::start(root.path()).unwrap();
        control
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let address = url.trim_start_matches("http://").trim_end_matches('/');
        let index = String::from_utf8(http(address, "GET", "/", &[])).unwrap();
        assert!(index.contains("Cross-Origin-Embedder-Policy: require-corp"));
        assert!(index.contains("/__acacia_test/bridge.js"));
        assert!(
            String::from_utf8(http(address, "GET", "/%2e%2e/escape", &[]))
                .unwrap()
                .starts_with("HTTP/1.1 404")
        );
        control
            .write_all(b"{\"id\":7,\"request\":\"Shutdown\"}\n")
            .unwrap();
        let request = http(address, "GET", "/__acacia_test/next", &[]);
        assert!(request.ends_with(b"{\"id\":7,\"request\":\"Shutdown\"}\n"));
        let reply = b"{\"id\":7,\"response\":{\"Stopped\":{\"Ok\":null}}}";
        assert!(http(address, "POST", "/__acacia_test/answer", reply).starts_with(b"HTTP/1.1 204"));
        let mut response = String::new();
        BufReader::new(control).read_line(&mut response).unwrap();
        assert_eq!(response.trim_end().as_bytes(), reply);
        server.close().unwrap();
    }
}
