//! A static file server for browser fixtures that need cross-origin isolation.
//!
//! [`serve_isolated`] serves one directory on a free loopback port. Every
//! response carries the COOP and COEP headers that make a page cross-origin
//! isolated, and is never cached. Only GET and HEAD of files inside the
//! directory are answered, and a directory serves its `index.html`. Dropping
//! the [`IsolatedServer`] stops it.

use std::{
    fs,
    io::{self, Read, Write},
    net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream},
    path::{Component, Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    thread::{self, JoinHandle},
    time::Duration,
};

const CONNECTION_TIMEOUT: Duration = Duration::from_secs(5);
const MAX_REQUEST_HEAD_BYTES: usize = 64 * 1024;
const MAX_REQUEST_LINE_BYTES: usize = 8 * 1024;
const READ_BUFFER_BYTES: usize = 1024;
const TEXT_CONTENT_TYPE: &str = "text/plain; charset=utf-8";
const FALLBACK_CONTENT_TYPE: &str = "application/octet-stream";
const MIME_TYPES: [(&str, &str); 16] = [
    ("html", "text/html; charset=utf-8"),
    ("js", "text/javascript; charset=utf-8"),
    ("mjs", "text/javascript; charset=utf-8"),
    ("wasm", "application/wasm"),
    ("css", "text/css; charset=utf-8"),
    ("json", "application/json; charset=utf-8"),
    ("png", "image/png"),
    ("jpg", "image/jpeg"),
    ("svg", "image/svg+xml"),
    ("ico", "image/x-icon"),
    ("wav", "audio/wav"),
    ("ogg", "audio/ogg"),
    ("opus", "audio/opus"),
    ("flac", "audio/flac"),
    ("mp4", "video/mp4"),
    ("webm", "video/webm"),
];

/// A server [`serve_isolated`] started, stopped when dropped.
pub struct IsolatedServer {
    url: String,
    address: SocketAddr,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl IsolatedServer {
    /// The served directory's URL, `http://127.0.0.1:<port>/`.
    pub fn url(&self) -> &str {
        &self.url
    }
}

impl Drop for IsolatedServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        // The accept loop sees the flag only once `accept` returns, so one
        // connection wakes it. A refused one means the loop already ended.
        let _ = TcpStream::connect(self.address);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Serves `root` on a free loopback port until the returned server is dropped.
///
/// Panics naming what failed when the root is not a directory or the server
/// cannot start.
pub fn serve_isolated(root: &Path) -> IsolatedServer {
    let root = canonical_root(root).unwrap_or_else(|error| panic!("{error}"));
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap_or_else(|error| panic!("bind the isolated server to 127.0.0.1: {error}"));
    let address = listener
        .local_addr()
        .unwrap_or_else(|error| panic!("read the isolated server's address: {error}"));
    let stop = Arc::new(AtomicBool::new(false));
    let thread = thread::Builder::new()
        .name("acacia-serve-isolated".to_string())
        .spawn({
            let stop = Arc::clone(&stop);
            move || serve(&listener, &root, &stop)
        })
        .unwrap_or_else(|error| panic!("spawn the isolated server thread: {error}"));
    IsolatedServer {
        url: format!("http://127.0.0.1:{}/", address.port()),
        address,
        stop,
        thread: Some(thread),
    }
}

fn canonical_root(directory: &Path) -> Result<PathBuf, String> {
    let root = directory
        .canonicalize()
        .map_err(|error| format!("open web root {}: {error}", directory.display()))?;
    if !root.is_dir() {
        return Err(format!(
            "web root {} is not a directory",
            directory.display()
        ));
    }
    Ok(root)
}

fn serve(listener: &TcpListener, root: &Path, stop: &AtomicBool) {
    loop {
        let accepted = listener.accept();
        if stop.load(Ordering::SeqCst) {
            return;
        }
        match accepted {
            Ok((stream, _)) => spawn_connection(stream, root.to_path_buf()),
            Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
            Err(error) => panic!("accept an isolated server connection: {error}"),
        }
    }
}

// Each connection gets its own thread, so a connection the browser opens
// speculatively and leaves idle blocks nothing.
fn spawn_connection(stream: TcpStream, root: PathBuf) {
    thread::Builder::new()
        .name("acacia-serve-isolated-connection".to_string())
        .spawn(move || {
            if let Err(error) = serve_connection(stream, &root) {
                eprintln!("isolated server request failed: {error}");
            }
        })
        .unwrap_or_else(|error| panic!("spawn an isolated server connection thread: {error}"));
}

fn serve_connection(mut stream: TcpStream, root: &Path) -> io::Result<()> {
    stream.set_read_timeout(Some(CONNECTION_TIMEOUT))?;
    stream.set_write_timeout(Some(CONNECTION_TIMEOUT))?;

    let request = match read_request(&mut stream)? {
        RequestRead::Empty => return Ok(()),
        RequestRead::BadRequest => {
            return write_error(&mut stream, 400, "Bad Request", b"bad request\n", false);
        }
        RequestRead::Request(request) => request,
    };
    let head_only = request.method == RequestMethod::Head;
    if request.method == RequestMethod::Unsupported {
        return write_error(
            &mut stream,
            405,
            "Method Not Allowed",
            b"method not allowed\n",
            false,
        );
    }

    let file = match resolve_request_path(root, &request.target) {
        Ok(file) => file,
        Err(PathResolutionError::BadRequest) => {
            return write_error(&mut stream, 400, "Bad Request", b"bad request\n", head_only);
        }
        Err(PathResolutionError::NotFound) => {
            return write_error(&mut stream, 404, "Not Found", b"not found\n", head_only);
        }
    };
    let body = match fs::read(&file.path) {
        Ok(body) => body,
        Err(_) => {
            return write_error(&mut stream, 404, "Not Found", b"not found\n", head_only);
        }
    };
    write_response(&mut stream, 200, "OK", file.content_type, &body, head_only)
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum RequestMethod {
    Get,
    Head,
    Unsupported,
}

#[derive(Debug, Eq, PartialEq)]
struct Request {
    method: RequestMethod,
    target: String,
}

#[derive(Debug, Eq, PartialEq)]
enum RequestRead {
    Empty,
    BadRequest,
    Request(Request),
}

fn read_request(stream: &mut TcpStream) -> io::Result<RequestRead> {
    let mut request_head = Vec::with_capacity(READ_BUFFER_BYTES);
    let mut buffer = [0_u8; READ_BUFFER_BYTES];
    loop {
        if request_head_complete(&request_head) {
            break;
        }
        if request_head.len() >= MAX_REQUEST_HEAD_BYTES {
            return Ok(RequestRead::BadRequest);
        }
        let remaining = MAX_REQUEST_HEAD_BYTES - request_head.len();
        let read_limit = remaining.min(buffer.len());
        let read = stream.read(&mut buffer[..read_limit])?;
        if read == 0 {
            break;
        }
        request_head.extend_from_slice(&buffer[..read]);
    }
    if request_head.is_empty() {
        return Ok(RequestRead::Empty);
    }

    let line_end = request_head
        .iter()
        .position(|byte| *byte == b'\n')
        .unwrap_or(request_head.len());
    let request_line = &request_head[..line_end];
    let request_line = request_line.strip_suffix(b"\r").unwrap_or(request_line);
    if request_line.len() > MAX_REQUEST_LINE_BYTES {
        return Ok(RequestRead::BadRequest);
    }
    let request_line = match std::str::from_utf8(request_line) {
        Ok(request_line) => request_line,
        Err(_) => return Ok(RequestRead::BadRequest),
    };
    let mut parts = request_line.split_ascii_whitespace();
    let (Some(method), Some(target), Some(version)) = (parts.next(), parts.next(), parts.next())
    else {
        return Ok(RequestRead::BadRequest);
    };
    if parts.next().is_some() || !version.starts_with("HTTP/") {
        return Ok(RequestRead::BadRequest);
    }
    let method = match method {
        "GET" => RequestMethod::Get,
        "HEAD" => RequestMethod::Head,
        _ => RequestMethod::Unsupported,
    };
    Ok(RequestRead::Request(Request {
        method,
        target: target.to_string(),
    }))
}

fn request_head_complete(request: &[u8]) -> bool {
    request.windows(4).any(|bytes| bytes == b"\r\n\r\n")
        || request.windows(2).any(|bytes| bytes == b"\n\n")
}

#[derive(Debug, Eq, PartialEq)]
struct ResolvedFile {
    path: PathBuf,
    content_type: &'static str,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum PathResolutionError {
    BadRequest,
    NotFound,
}

fn resolve_request_path(root: &Path, target: &str) -> Result<ResolvedFile, PathResolutionError> {
    let encoded_path = target.split(['?', '#']).next().unwrap_or(target);
    if !encoded_path.starts_with('/') {
        return Err(PathResolutionError::BadRequest);
    }
    let decoded = percent_decode(encoded_path).ok_or(PathResolutionError::BadRequest)?;
    if decoded.contains('\0') || decoded.contains('\\') {
        return Err(PathResolutionError::BadRequest);
    }

    let mut relative = PathBuf::new();
    for component in Path::new(decoded.trim_start_matches('/')).components() {
        match component {
            Component::Normal(part) => relative.push(part),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => {
                return Err(PathResolutionError::BadRequest);
            }
        }
    }

    let requested = root.join(relative);
    let resolved = requested
        .canonicalize()
        .map_err(|_| PathResolutionError::NotFound)?;
    if !resolved.starts_with(root) {
        return Err(PathResolutionError::BadRequest);
    }
    let content_path = if resolved.is_dir() {
        requested.join("index.html")
    } else {
        requested
    };
    let resolved = content_path
        .canonicalize()
        .map_err(|_| PathResolutionError::NotFound)?;
    if !resolved.starts_with(root) {
        return Err(PathResolutionError::BadRequest);
    }
    if !resolved.is_file() {
        return Err(PathResolutionError::NotFound);
    }

    Ok(ResolvedFile {
        path: resolved,
        content_type: content_type(&content_path),
    })
}

fn percent_decode(value: &str) -> Option<String> {
    let bytes = value.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%' {
            let high = *bytes.get(index + 1)?;
            let low = *bytes.get(index + 2)?;
            decoded.push(hex_value(high)? * 16 + hex_value(low)?);
            index += 3;
        } else {
            decoded.push(bytes[index]);
            index += 1;
        }
    }
    String::from_utf8(decoded).ok()
}

fn hex_value(value: u8) -> Option<u8> {
    match value {
        b'0'..=b'9' => Some(value - b'0'),
        b'a'..=b'f' => Some(value - b'a' + 10),
        b'A'..=b'F' => Some(value - b'A' + 10),
        _ => None,
    }
}

fn content_type(path: &Path) -> &'static str {
    let Some(extension) = path.extension().and_then(|extension| extension.to_str()) else {
        return FALLBACK_CONTENT_TYPE;
    };
    MIME_TYPES
        .iter()
        .find(|(known, _)| extension.eq_ignore_ascii_case(known))
        .map(|(_, mime)| *mime)
        .unwrap_or(FALLBACK_CONTENT_TYPE)
}

fn write_error(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    body: &[u8],
    head_only: bool,
) -> io::Result<()> {
    write_response(stream, status, reason, TEXT_CONTENT_TYPE, body, head_only)
}

fn write_response(
    stream: &mut TcpStream,
    status: u16,
    reason: &str,
    content_type: &str,
    body: &[u8],
    head_only: bool,
) -> io::Result<()> {
    write!(
        stream,
        "HTTP/1.1 {status} {reason}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Cross-Origin-Opener-Policy: same-origin\r\n\
         Cross-Origin-Embedder-Policy: require-corp\r\n\
         Cache-Control: no-store\r\n\
         Connection: close\r\n\r\n",
        body.len()
    )?;
    if !head_only {
        stream.write_all(body)?;
    }
    stream.flush()
}

#[cfg(test)]
#[path = "tests/serve.rs"]
mod tests;
