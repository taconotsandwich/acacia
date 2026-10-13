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
