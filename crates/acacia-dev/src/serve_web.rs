use std::{
    fs,
    io::{self, Read, Write},
    net::{Ipv4Addr, TcpListener, TcpStream},
    path::{Component, Path, PathBuf},
    thread,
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

#[derive(Debug, clap::Parser)]
#[command(
    disable_help_flag = true,
    disable_version_flag = true,
    args_override_self = true,
    color = clap::ColorChoice::Never
)]
struct ServeWebOptions {
    #[arg(value_name = "DIR")]
    directory: Option<PathBuf>,
    #[arg(long, value_name = "N")]
    port: Option<u16>,
    #[arg(short, long)]
    help: bool,
}

impl ServeWebOptions {
    fn parse(mut args: Vec<String>) -> Result<Self, String> {
        if args.len() == 1 && args[0] == "help" {
            args[0] = "--help".to_string();
        }
        acacia_dev_bundle::parse_clap("serve-web", &args)
    }
}

pub(super) fn serve_web(args: Vec<String>) -> Result<(), String> {
    let options = ServeWebOptions::parse(args)?;
    if options.help {
        print_help();
        return Ok(());
    }

    let directory = options
        .directory
        .ok_or_else(|| "serve-web: missing required argument <DIR>".to_string())?;
    let port = options
        .port
        .ok_or_else(|| "serve-web: missing required option --port <N>".to_string())?;
    let root = canonical_root(&directory)?;
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port))
        .map_err(|error| format!("bind serve-web to 127.0.0.1:{port}: {error}"))?;
    let address = listener
        .local_addr()
        .map_err(|error| format!("read serve-web address: {error}"))?;
    println!("http://127.0.0.1:{}/", address.port());
    io::stdout()
        .flush()
        .map_err(|error| format!("print serve-web URL: {error}"))?;

    serve(listener, root)
}

fn print_help() {
    println!("cargo run -p acacia-dev -- serve-web <dir> --port <n>");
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

fn serve(listener: TcpListener, root: PathBuf) -> Result<(), String> {
    loop {
        let (stream, _) = match listener.accept() {
            Ok(connection) => connection,
            Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
            Err(error) => return Err(format!("accept serve-web connection: {error}")),
        };
        spawn_connection(stream, root.clone())?;
    }
}

fn spawn_connection(stream: TcpStream, root: PathBuf) -> Result<(), String> {
    thread::Builder::new()
        .name("acacia-serve-web".to_string())
        .spawn(move || {
            if let Err(error) = serve_connection(stream, &root) {
                eprintln!("serve-web request failed: {error}");
            }
        })
        .map(|_| ())
        .map_err(|error| format!("spawn serve-web connection thread: {error}"))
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
#[path = "tests/serve_web/mod.rs"]
mod tests;
