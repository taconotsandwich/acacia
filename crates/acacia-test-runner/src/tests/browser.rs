use super::*;
use acacia_chrome_for_testing::Missing;
use std::io::{Read, Write};
use std::net::TcpStream;

#[test]
fn the_browser_launches_off_the_keychain() {
    let arguments = arguments(Path::new("profile"), "http://127.0.0.1:1/".into());
    for flag in CREDENTIAL_ISOLATION_ARGS {
        assert!(
            arguments.iter().any(|argument| argument == flag),
            "{flag} is missing from {arguments:?}"
        );
    }
}

#[test]
fn an_unset_browser_path_is_reported_by_name() {
    let message = browser_executable(None).unwrap_err();
    assert_eq!(message, Missing::NotConfigured.to_string());
    assert!(message.starts_with(PATH_ENV), "{message}");
}

#[test]
fn the_bridge_outlives_a_connection_the_browser_drops_unused() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("index.html"), "<canvas></canvas>").unwrap();
    let (mut server, _control, url) = BrowserServer::start(root.path()).unwrap();
    let address = url.trim_start_matches("http://").trim_end_matches('/');
    // Chrome preconnects, then closes the idle socket when it flushes its pool.
    drop(TcpStream::connect(address).unwrap());
    let mut stream = TcpStream::connect(address).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    write!(stream, "GET / HTTP/1.1\r\nHost: {address}\r\n\r\n").unwrap();
    let mut response = Vec::new();
    stream.read_to_end(&mut response).unwrap();
    assert!(
        response.starts_with(b"HTTP/1.1 200"),
        "{}",
        String::from_utf8_lossy(&response)
    );
    server.close().unwrap();
}
