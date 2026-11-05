//! `Browser::navigate` returns once the new document has fired its load
//! event, so a test never reads a page that is still loading.

use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    thread,
    time::{Duration, Instant},
};

use acacia_browser_test_support::{Browser, Launch, Missing, chrome_for_testing};
use serde_json::json;

/// How long the server holds back each page's stylesheet, which delays the
/// page's load event.
const DELAY: Duration = Duration::from_secs(1);

#[test]
fn navigate_returns_after_the_load_event() {
    let chrome = match chrome_for_testing() {
        Ok(chrome) => chrome,
        Err(missing @ Missing::NotConfigured) => {
            println!("browser navigate: not run, {missing}");
            return;
        }
        Err(missing) => panic!("{missing}"),
    };
    let port = serve_slow_stylesheets();
    let mut browser = Browser::launch(&chrome, Launch::default());
    for page in ["first", "second"] {
        let started = Instant::now();
        browser.navigate(&format!("http://127.0.0.1:{port}/{page}"));
        let took = started.elapsed();
        assert!(
            took >= DELAY,
            "navigating to {page} returned after {took:?}, before its stylesheet arrived"
        );
        assert_eq!(
            browser.evaluate("[document.title, document.readyState]"),
            json!([page, "complete"])
        );
    }
}

/// Serves `/<name>`, a page titled `<name>` whose stylesheet `/<name>.css`
/// arrives after DELAY, on a loopback port it returns.
fn serve_slow_stylesheets() -> u16 {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind a loopback port");
    let port = listener.local_addr().expect("the bound address").port();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            thread::spawn(move || respond(stream));
        }
    });
    port
}

fn respond(mut stream: TcpStream) {
    let mut request = Vec::new();
    let mut buffer = [0; 1024];
    while !request.windows(4).any(|end| end == b"\r\n\r\n") {
        match stream.read(&mut buffer) {
            Ok(0) | Err(_) => return,
            Ok(read) => request.extend_from_slice(&buffer[..read]),
        }
    }
    let request = String::from_utf8_lossy(&request);
    let name = request
        .split_whitespace()
        .nth(1)
        .unwrap_or_default()
        .trim_start_matches('/');
    let (kind, body) = if name.ends_with(".css") {
        thread::sleep(DELAY);
        ("text/css", String::new())
    } else {
        (
            "text/html",
            format!(
                "<!doctype html><title>{name}</title><link rel=\"stylesheet\" href=\"{name}.css\">"
            ),
        )
    };
    let _ = write!(
        stream,
        "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nContent-Length: {}\r\n\
         Cache-Control: no-store\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}
