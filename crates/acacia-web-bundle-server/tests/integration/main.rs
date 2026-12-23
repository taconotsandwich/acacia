//! Drives a server the way a browser does, over real sockets.

// A shell script stands in for the browser.
#[cfg(unix)]
mod browser;
mod console;
mod files;
mod lifetime;
mod requests;
mod routes;

use std::{
    fs,
    io::{Read, Write},
    net::{Shutdown, SocketAddr, TcpStream},
    path::Path,
    sync::Arc,
    time::Duration,
};

use acacia_web_bundle_server::{WebBundleResponse, WebBundleRoutes, WebBundleServer, WebBundleServerOptions};
use tempfile::TempDir;

/// How long the server waits for a client that neither sends nor reads.
const CONNECTION_TIMEOUT: Duration = Duration::from_secs(5);
/// Ends a test whose server never answers.
const CLIENT_TIMEOUT: Duration = Duration::from_secs(60);

/// A bundle of these files, whose index is `player` unless they hold another.
fn bundle(files: &[(&str, &str)]) -> TempDir {
    let bundle = tempfile::tempdir().unwrap();
    fs::write(bundle.path().join("index.html"), "player").unwrap();
    for (name, contents) in files {
        let file = bundle.path().join(name);
        fs::create_dir_all(file.parent().unwrap()).unwrap();
        fs::write(file, contents).unwrap();
    }
    bundle
}

fn serve(root: &Path) -> WebBundleServer {
    WebBundleServer::start(root, WebBundleServerOptions::default()).unwrap()
}

fn serve_routes(root: &Path, routes: impl WebBundleRoutes + 'static) -> WebBundleServer {
    WebBundleServer::start(
        root,
        WebBundleServerOptions {
            routes: Some(Arc::new(routes)),
            ..Default::default()
        },
    )
    .unwrap()
}

fn connect(address: SocketAddr) -> TcpStream {
    let client = TcpStream::connect(address).unwrap();
    client.set_read_timeout(Some(CLIENT_TIMEOUT)).unwrap();
    client.set_write_timeout(Some(CLIENT_TIMEOUT)).unwrap();
    client.set_nodelay(true).unwrap();
    client
}

struct Response {
    /// The status line and headers, up to the empty line.
    head: String,
    body: Vec<u8>,
}

impl Response {
    fn read(mut client: TcpStream) -> Self {
        let mut bytes = Vec::new();
        client.read_to_end(&mut bytes).unwrap();
        let end = bytes
            .windows(4)
            .position(|end| end == b"\r\n\r\n")
            .unwrap_or_else(|| panic!("no response head in {:?}", String::from_utf8_lossy(&bytes)));
        Self {
            head: String::from_utf8(bytes[..end].to_vec()).unwrap(),
            body: bytes[end + 4..].to_vec(),
        }
    }

    fn status(&self) -> u16 {
        self.head.split(' ').nth(1).unwrap().parse().unwrap()
    }

    fn header(&self, name: &str) -> Option<&str> {
        self.head
            .lines()
            .filter_map(|line| line.split_once(": "))
            .find(|(header, _)| *header == name)
            .map(|(_, value)| value)
    }

    fn text(&self) -> &str {
        str::from_utf8(&self.body).unwrap()
    }
}

/// Sends a whole request and reads its answer.
fn exchange(address: SocketAddr, request: impl AsRef<[u8]>) -> Response {
    let mut client = connect(address);
    client.write_all(request.as_ref()).unwrap();
    Response::read(client)
}

/// Sends what there is of a request, then ends the client's side.
fn cut_exchange(address: SocketAddr, request: impl AsRef<[u8]>) -> Response {
    let mut client = connect(address);
    client.write_all(request.as_ref()).unwrap();
    client.shutdown(Shutdown::Write).unwrap();
    Response::read(client)
}

fn get(address: SocketAddr, path: &str) -> Response {
    exchange(address, format!("GET {path} HTTP/1.1\r\nHost: localhost\r\n\r\n"))
}

fn post(address: SocketAddr, path: &str, body: &[u8]) -> Response {
    let head = format!(
        "POST {path} HTTP/1.1\r\nHost: localhost\r\nContent-Length: {}\r\n\r\n",
        body.len()
    );
    exchange(address, [head.as_bytes(), body].concat())
}

fn plain(status: u16, body: impl Into<Vec<u8>>) -> WebBundleResponse {
    WebBundleResponse {
        status,
        content_type: "text/plain",
        body: body.into(),
    }
}
