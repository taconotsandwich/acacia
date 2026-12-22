use std::{io::Write, net::Shutdown, thread, time::Duration};

use acacia_web_bundle_server::{WebBundleResponse, WebBundleRoutes};

use crate::{Response, bundle, connect, cut_exchange, exchange, get, plain, post, serve, serve_routes};

const MAX_REQUEST_LINE_BYTES: usize = 8192;
const MAX_HEAD_BYTES: usize = 64 * 1024;
const MAX_BODY_BYTES: usize = 16 * 1024 * 1024;

/// Answers with the length of the body it got and the body's last byte.
struct BodyRoutes;

impl WebBundleRoutes for BodyRoutes {
    fn answer(&self, _method: &str, _path: &str, body: &[u8]) -> Option<WebBundleResponse> {
        Some(plain(200, format!("{} {:?}", body.len(), body.last())))
    }
}

/// A request line of `bytes` bytes, for a file no bundle has.
fn request_line(bytes: usize) -> String {
    let around = "GET / HTTP/1.1".len();
    format!("GET /{} HTTP/1.1", "a".repeat(bytes - around))
}

#[test]
fn a_request_line_over_the_limit_is_refused() {
    let bundle = bundle(&[]);
    let server = serve(bundle.path());
    let longest = request_line(MAX_REQUEST_LINE_BYTES);
    let too_long = request_line(MAX_REQUEST_LINE_BYTES + 1);

    for line_end in ["\r\n", "\n"] {
        let request = |line: &str| format!("{line}{line_end}Host: localhost{line_end}{line_end}");
        assert_eq!(exchange(server.address(), request(&longest)).status(), 404);
        assert_eq!(exchange(server.address(), request(&too_long)).status(), 414);
    }
    let endless = exchange(server.address(), "a".repeat(2 * MAX_HEAD_BYTES));
    assert_eq!(endless.status(), 414);
    let long_header = format!(
        "GET / HTTP/1.1\r\nPad: {}\r\n\r\n",
        "a".repeat(MAX_REQUEST_LINE_BYTES + 1)
    );
    assert_eq!(exchange(server.address(), long_header).status(), 200);
}

#[test]
fn a_head_over_the_limit_is_refused() {
    let bundle = bundle(&[]);
    let server = serve(bundle.path());
    let request = |bytes: usize| {
        let around = "GET / HTTP/1.1\r\nPad: \r\n\r\n".len();
        format!("GET / HTTP/1.1\r\nPad: {}\r\n\r\n", "a".repeat(bytes - around))
    };

    assert_eq!(exchange(server.address(), request(MAX_HEAD_BYTES)).status(), 200);
    assert_eq!(exchange(server.address(), request(MAX_HEAD_BYTES + 1)).status(), 431);
    // The limit falls between two whole lines.
    let lines = format!("GET / HTTP/1.1\r\n{}", "Pad: 789abcdef\r\n".repeat(MAX_HEAD_BYTES / 16));
    assert_eq!(exchange(server.address(), lines).status(), 431);
}

#[test]
fn a_body_over_the_limit_is_refused() {
    let bundle = bundle(&[]);
    let server = serve_routes(bundle.path(), BodyRoutes);
    let mut body = vec![b'a'; MAX_BODY_BYTES];
    body[MAX_BODY_BYTES - 1] = b'z';

    let longest = post(server.address(), "/", &body);
    assert_eq!((longest.status(), longest.text()), (200, "16777216 Some(122)"));
    // The client sends all of it before it looks for the answer.
    body.push(b'a');
    assert_eq!(post(server.address(), "/", &body).status(), 413);
}

#[test]
fn a_malformed_request_is_refused() {
    let bundle = bundle(&[]);
    let server = serve(bundle.path());

    for request in [
        &b"\r\n\r\n"[..],
        b"GET\r\n\r\n",
        b"GET /\r\n\r\n",
        b"GET / HTTP/1.1 extra\r\n\r\n",
        b"GET / FTP/1.1\r\n\r\n",
        b"GET /\xff HTTP/1.1\r\n\r\n",
        b"GET / HTTP/1.1\r\nPad: \xff\r\n\r\n",
        b"GET / HTTP/1.1\r\nContent-Length: ten\r\n\r\n",
        b"GET / HTTP/1.1\r\nContent-Length: -1\r\n\r\n",
        b"POST / HTTP/1.1\r\nTransfer-Encoding: chunked\r\n\r\n0\r\n\r\n",
    ] {
        let response = exchange(server.address(), request);
        assert_eq!(response.status(), 400, "{:?}", String::from_utf8_lossy(request));
    }
}

#[test]
fn a_request_cut_short_is_malformed() {
    let bundle = bundle(&[]);
    let server = serve(bundle.path());

    for request in [
        "G",
        "GET / HTTP/1.1",
        "GET / HTTP/1.1\r\n",
        "GET / HTTP/1.1\r\nHost: localhost\r\n",
        "GET / HTTP/1.1\r\nContent-Length: 5\r\n\r\nfour",
        "GET / HTTP/1.1\r\nContent-Length: 5\r\n\r\n",
    ] {
        assert_eq!(cut_exchange(server.address(), request).status(), 400, "{request:?}");
    }
}

#[test]
fn a_loosely_written_request_is_answered() {
    let bundle = bundle(&[]);
    let server = serve(bundle.path());

    let spaced = exchange(server.address(), "GET   /   HTTP/1.1\nHeader without a colon\n\n");
    assert_eq!((spaced.status(), spaced.text()), (200, "player"));
}

#[test]
fn only_get_and_head_reach_the_files() {
    let bundle = bundle(&[]);
    let server = serve(bundle.path());

    for method in ["POST", "PUT", "DELETE", "OPTIONS", "get"] {
        let response = exchange(server.address(), format!("{method} / HTTP/1.1\r\n\r\n"));
        assert_eq!(response.status(), 405, "{method}");
    }
    assert_eq!(post(server.address(), "/index.html", b"body").status(), 405);
}

#[test]
fn a_request_that_arrives_in_parts_is_read_whole() {
    let bundle = bundle(&[]);
    let server = serve_routes(bundle.path(), BodyRoutes);

    let mut client = connect(server.address());
    for part in [
        "PO",
        "ST / HT",
        "TP/1.1\r",
        "\ncontent-LENGTH :",
        " 6\r\n\r",
        "\nab",
        "cde",
        "fgh",
    ] {
        client.write_all(part.as_bytes()).unwrap();
        thread::sleep(Duration::from_millis(5));
    }
    // What follows the stated length is no part of the body.
    assert_eq!(Response::read(client).text(), "6 Some(102)");
}

#[test]
fn a_connection_that_sends_nothing_gets_no_answer() {
    use std::io::Read;

    let bundle = bundle(&[]);
    let server = serve(bundle.path());

    let mut client = connect(server.address());
    client.shutdown(Shutdown::Write).unwrap();
    let mut answer = Vec::new();
    client.read_to_end(&mut answer).unwrap();
    assert!(answer.is_empty());
    assert_eq!(get(server.address(), "/").text(), "player");
}
