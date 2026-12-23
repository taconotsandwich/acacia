use super::*;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

#[test]
fn the_bridge_outlives_a_connection_the_browser_drops_unused() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("index.html"), "<canvas></canvas>").unwrap();
    let (mut server, _control, url) = BrowserServer::start(root.path()).unwrap();
    let address = url.trim_start_matches("http://").trim_end_matches('/');
    // Chrome preconnects, then closes the idle socket when it flushes its pool.
    drop(TcpStream::connect(address).unwrap());
    let mut stream = TcpStream::connect(address).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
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

/// A lease whose browser is a script that runs until it is ended, with its
/// process id, and whose session has failed.
#[cfg(unix)]
fn failed_lease(root: &Path) -> (BrowserLease, u32) {
    let script = root.join("chrome");
    let runs = "#!/bin/sh\necho $$ > \"$0.new\" && mv \"$0.new\" \"$0.id\"\nsleep 600\n";
    acacia_process_supervisor::write_executable(&script, runs.as_bytes()).unwrap();
    std::fs::write(root.join("index.html"), "<canvas></canvas>").unwrap();
    let (server, control, url) = BrowserServer::start(root).unwrap();
    drop(control);
    let mut page = TcpStream::connect(url.trim_start_matches("http://").trim_end_matches('/')).unwrap();
    page.write_all(b"GET /__acacia_test/next HTTP/1.1\r\n\r\n").unwrap();
    page.read_to_end(&mut Vec::new()).unwrap();
    let browser = HeadlessBrowser::open(&script, &url).unwrap();
    let started = Instant::now();
    let id = loop {
        if let Ok(id) = std::fs::read_to_string(root.join("chrome.id")) {
            break id.trim().parse().unwrap();
        }
        assert!(started.elapsed() < Duration::from_secs(60), "the script never started");
        std::thread::sleep(Duration::from_millis(5));
    };
    (BrowserLease { browser, server }, id)
}

#[cfg(unix)]
#[test]
fn closing_a_lease_ends_its_browser_and_tells_why_its_session_failed() {
    let root = tempfile::tempdir().unwrap();
    let (mut lease, browser) = failed_lease(root.path());
    assert!(acacia_process_supervisor::process_is_running(browser).unwrap());
    assert_eq!(lease.close(), Err("browser test control channel closed".to_owned()));
    assert!(!acacia_process_supervisor::process_is_running(browser).unwrap());
    assert_eq!(lease.close(), Ok(()));
}

#[cfg(unix)]
#[test]
fn closing_a_lease_tells_the_failure_of_its_browser_and_of_its_session() {
    use std::os::unix::process::CommandExt;

    let root = tempfile::tempdir().unwrap();
    let (mut lease, browser) = failed_lease(root.path());
    // It is in the browser's group, and nothing reaps it before the close ends.
    let mut helper = std::process::Command::new("sleep")
        .arg("600")
        .process_group(i32::try_from(browser).unwrap())
        .spawn()
        .unwrap();
    assert_eq!(
        lease.close(),
        Err("browser process containment remained populated; browser test control channel closed".to_owned())
    );
    helper.wait().unwrap();
}
