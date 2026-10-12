use super::*;
use std::{
    fs,
    io::{Read, Write},
    net::{Shutdown, SocketAddr, TcpListener, TcpStream},
    thread,
    time::Duration,
};

const CLIENT_TIMEOUT: Duration = Duration::from_secs(5);

#[test]
fn serves_files_and_errors_with_isolation_headers() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("index.html"), b"home").unwrap();
    fs::write(temp.path().join("app.wasm"), b"\0asm").unwrap();
    let root = temp.path().canonicalize().unwrap();

    let index = request_once(
        &root,
        b"GET /index.html HTTP/1.1\r\nHost: localhost\r\n\r\n",
    );
    assert_response(&index, 200, "text/html; charset=utf-8", Some(b"home"));

    let directory = request_once(&root, b"GET   /   HTTP/1.1\nHeader without a colon\n\n");
    assert_response(&directory, 200, "text/html; charset=utf-8", Some(b"home"));

    let wasm = request_once(&root, b"GET /app.wasm HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert_response(&wasm, 200, "application/wasm", Some(b"\0asm"));

    let missing = request_once(&root, b"GET /missing HTTP/1.1\r\nHost: localhost\r\n\r\n");
    assert_response(&missing, 404, TEXT_CONTENT_TYPE, None);

    let traversal = request_once(
        &root,
        b"GET /../etc/passwd HTTP/1.1\r\nHost: localhost\r\n\r\n",
    );
    assert_response(&traversal, 400, TEXT_CONTENT_TYPE, None);
}

#[test]
fn head_returns_the_get_headers_without_a_body() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("index.html"), b"player").unwrap();
    let root = temp.path().canonicalize().unwrap();

    let response = request_once(
        &root,
        b"HEAD /index.html HTTP/1.1\r\nHost: localhost\r\n\r\n",
    );

    assert_response(&response, 200, "text/html; charset=utf-8", Some(b""));
    assert_eq!(response.header("content-length"), Some("6"));
}

#[test]
fn mime_table_covers_every_web_bundle_extension() {
    for (file, expected) in [
        ("index.html", "text/html; charset=utf-8"),
        ("app.js", "text/javascript; charset=utf-8"),
        ("worker.mjs", "text/javascript; charset=utf-8"),
        ("runtime.wasm", "application/wasm"),
        ("style.css", "text/css; charset=utf-8"),
        ("manifest.json", "application/json; charset=utf-8"),
        ("image.png", "image/png"),
        ("photo.jpg", "image/jpeg"),
        ("icon.svg", "image/svg+xml"),
        ("favicon.ico", "image/x-icon"),
        ("sound.wav", "audio/wav"),
        ("sound.ogg", "audio/ogg"),
        ("sound.opus", "audio/opus"),
        ("sound.flac", "audio/flac"),
        ("movie.mp4", "video/mp4"),
        ("movie.webm", "video/webm"),
    ] {
        assert_eq!(content_type(Path::new(file)), expected, "{file}");
    }
    assert_eq!(
        content_type(Path::new("asset.acaciapack")),
        "application/octet-stream"
    );
    assert_eq!(content_type(Path::new("RUNTIME.WASM")), "application/wasm");
}

#[test]
fn resolves_nested_indexes_and_rejects_encoded_traversal() {
    let temp = tempfile::tempdir().unwrap();
    fs::create_dir(temp.path().join("nested")).unwrap();
    fs::write(temp.path().join("nested/index.html"), b"nested").unwrap();
    let root = temp.path().canonicalize().unwrap();

    let nested = resolve_request_path(&root, "/nested/?cache=off").unwrap();
    assert_eq!(nested.path, root.join("nested/index.html"));
    assert_eq!(nested.content_type, "text/html; charset=utf-8");
    for target in ["/%2e%2e/secret", "/..%2fsecret", "/..\\secret", "/%"] {
        assert_eq!(
            resolve_request_path(&root, target),
            Err(PathResolutionError::BadRequest),
            "{target}"
        );
    }
}

#[test]
fn serve_isolated_answers_on_its_url_until_dropped() {
    let temp = tempfile::tempdir().unwrap();
    fs::write(temp.path().join("index.html"), b"home").unwrap();
    let server = serve_isolated(temp.path());
    let address = server.address;
    assert_eq!(
        server.url(),
        format!("http://127.0.0.1:{}/", address.port())
    );

    let response = parse_response(send_request(
        address,
        b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n",
    ));
    assert_response(&response, 200, "text/html; charset=utf-8", Some(b"home"));

    drop(server);
    assert!(
        TcpStream::connect(address).is_err(),
        "the server still accepted a connection after it was dropped"
    );
}

#[derive(Debug)]
struct Response {
    status: u16,
    headers: Vec<(String, String)>,
    body: Vec<u8>,
}

impl Response {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(header, _)| header.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

fn request_once(root: &Path, request: &[u8]) -> Response {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let address = listener.local_addr().unwrap();
    let root = root.to_path_buf();
    let server = thread::spawn(move || {
        let (stream, _) = listener.accept().unwrap();
        serve_connection(stream, &root).unwrap();
    });

    let response = send_request(address, request);
    server.join().unwrap();
    parse_response(response)
}

fn send_request(address: SocketAddr, request: &[u8]) -> Vec<u8> {
    let mut client = TcpStream::connect(address).unwrap();
    client.set_read_timeout(Some(CLIENT_TIMEOUT)).unwrap();
    client.set_write_timeout(Some(CLIENT_TIMEOUT)).unwrap();
    client.write_all(request).unwrap();
    client.shutdown(Shutdown::Write).unwrap();
    let mut response = Vec::new();
    client.read_to_end(&mut response).unwrap();
    response
}

fn parse_response(response: Vec<u8>) -> Response {
    let separator = response
        .windows(4)
        .position(|bytes| bytes == b"\r\n\r\n")
        .expect("response must end its headers");
    let head = std::str::from_utf8(&response[..separator]).unwrap();
    let mut lines = head.split("\r\n");
    let status = lines
        .next()
        .unwrap()
        .split_ascii_whitespace()
        .nth(1)
        .unwrap()
        .parse()
        .unwrap();
    let headers = lines
        .map(|line| {
            let (name, value) = line.split_once(':').unwrap();
            (name.to_string(), value.trim().to_string())
        })
        .collect();
    Response {
        status,
        headers,
        body: response[separator + 4..].to_vec(),
    }
}

fn assert_response(response: &Response, status: u16, content_type: &str, body: Option<&[u8]>) {
    assert_eq!(response.status, status);
    assert_eq!(response.header("content-type"), Some(content_type));
    assert_eq!(
        response.header("cross-origin-opener-policy"),
        Some("same-origin")
    );
    assert_eq!(
        response.header("cross-origin-embedder-policy"),
        Some("require-corp")
    );
    assert_eq!(response.header("cache-control"), Some("no-store"));
    assert_eq!(response.header("connection"), Some("close"));
    if let Some(body) = body {
        assert_eq!(response.body, body);
    }
}
