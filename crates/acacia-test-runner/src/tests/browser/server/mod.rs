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

fn log(level: &str, message: &str) -> TestLog {
    TestLog {
        frame: 0,
        level: level.to_owned(),
        message: message.to_owned(),
    }
}

fn levels_and_messages(lines: &[TestLog]) -> Vec<(&str, &str)> {
    lines
        .iter()
        .map(|line| (line.level.as_str(), line.message.as_str()))
        .collect()
}

/// Runs `script` as a module under node, as the generated bridge tests do.
fn run_js_module(script: &str) {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("page.mjs");
    std::fs::write(&path, script).unwrap();
    let output = std::process::Command::new("node")
        .arg(&path)
        .output()
        .unwrap_or_else(|error| panic!("failed to run node: {error}"));
    assert!(
        output.status.success(),
        "node failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

#[test]
fn everything_logged_before_an_answer_is_posted_before_it() {
    const PAGE: &str = r#"
const posts = [];
const written = [];
const frames = ['{"id":1,"request":"Shutdown"}'];
globalThis.addEventListener = () => {};
globalThis.fetch = async (url, options) => {
    if (url === '/__acacia_test/next') return {status: 200, text: async () => frames.shift()};
    // Slower than the answer: only waiting for it keeps the two in order.
    if (url === '/__acacia_test/console') await new Promise(resolve => setTimeout(resolve, 20));
    posts.push({url, body: options.body});
    return {status: 204};
};
console.error = (...args) => written.push(args);
globalThis.__acaciaTestExchange = async request => {
    console.error('caught', new Error('contained'));
    console.warn('careful');
    console.log({toString() { throw new Error('no text'); }});
    return JSON.stringify({id: JSON.parse(request).id, response: {Stopped: {Ok: null}}});
};
"#;
    const CHECK: &str = r#"
const lines = posts
    .filter(post => post.url === '/__acacia_test/console')
    .flatMap(post => JSON.parse(post.body));
if (lines.length !== 3) throw new Error(`console lines posted before the answer: ${JSON.stringify(lines)}`);
const [error, warning, info] = lines;
if (error.level !== 'error' || !error.message.startsWith('caught ') || !error.message.includes('contained')) {
    throw new Error(`console.error line: ${JSON.stringify(error)}`);
}
if (warning.level !== 'warning' || warning.message !== 'careful') {
    throw new Error(`console.warn line: ${JSON.stringify(warning)}`);
}
if (info.level !== 'info' || info.message !== '[unprintable]') {
    throw new Error(`console.log line: ${JSON.stringify(info)}`);
}
if (written.length !== 1 || written[0][0] !== 'caught') {
    throw new Error(`the page's own console saw: ${JSON.stringify(written)}`);
}
"#;
    run_js_module(&[PAGE, CONSOLE, BRIDGE, CHECK].concat());
}

#[test]
fn the_console_script_runs_while_the_page_parses_and_before_the_bridge() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("index.html"), "<canvas></canvas>").unwrap();
    let (mut server, _control, url) = BrowserServer::start(root.path()).unwrap();
    let address = url.trim_start_matches("http://").trim_end_matches('/');
    let index = String::from_utf8(http(address, "GET", "/", &[])).unwrap();
    // A classic script: a module would wait for parsing to end and run in document order with the
    // page's own modules, whose runtime can take its reference to the console first.
    let console = index
        .find("<script src=\"/__acacia_test/console.js\"></script>")
        .expect("the page loads the console script");
    let bridge = index.find("/__acacia_test/bridge.js").unwrap();
    assert!(console < bridge, "{index}");
    let script = String::from_utf8(http(address, "GET", "/__acacia_test/console.js", &[])).unwrap();
    assert!(script.starts_with("HTTP/1.1 200"), "{script}");
    assert!(script.contains("Content-Type: text/javascript"), "{script}");
    assert!(script.contains("__acaciaTestFlushConsole"), "{script}");
    server.close().unwrap();
}

#[test]
fn console_lines_are_kept_in_the_order_the_page_posted_them() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("index.html"), "<canvas></canvas>").unwrap();
    let (mut server, _control, url) = BrowserServer::start(root.path()).unwrap();
    let address = url.trim_start_matches("http://").trim_end_matches('/');
    let posts: [&[u8]; 2] = [
        br#"[{"frame":0,"level":"info","message":"first"},{"frame":0,"level":"error","message":"second"}]"#,
        br#"[{"frame":0,"level":"warning","message":"third"}]"#,
    ];
    for post in posts {
        let response = http(address, "POST", "/__acacia_test/console", post);
        assert!(
            response.starts_with(b"HTTP/1.1 204"),
            "{}",
            String::from_utf8_lossy(&response)
        );
    }
    let lines = server.take_console();
    assert_eq!(
        levels_and_messages(&lines),
        [("info", "first"), ("error", "second"), ("warning", "third")]
    );
    assert!(server.take_console().is_empty());
    server.close().unwrap();
}

#[test]
fn a_console_post_that_is_not_console_lines_is_refused() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("index.html"), "<canvas></canvas>").unwrap();
    let (mut server, _control, url) = BrowserServer::start(root.path()).unwrap();
    let address = url.trim_start_matches("http://").trim_end_matches('/');
    let response = http(address, "POST", "/__acacia_test/console", b"not json");
    let response = String::from_utf8(response).unwrap();
    assert!(response.starts_with("HTTP/1.1 400"), "{response}");
    assert!(response.contains("invalid console lines"), "{response}");
    assert!(server.take_console().is_empty());
    server.close().unwrap();
}

#[test]
fn console_text_past_the_bound_is_dropped_with_one_warning() {
    let mut console = Console::default();
    console.keep(vec![
        log("info", "kept"),
        log("error", &"x".repeat(MAX_BYTES)),
        log("info", "dropped"),
    ]);
    console.keep(vec![log("info", "also dropped")]);
    assert_eq!(
        levels_and_messages(&console.lines),
        [
            ("info", "kept"),
            ("warning", "browser console output truncated at 16 MiB")
        ]
    );
}

#[test]
fn shutdown_interrupts_an_incomplete_http_request() {
    assert_shutdown_interrupts(
        b"GET / HTTP/1.1\r\nHost:",
        "browser.incomplete-header-close",
    );
}

#[test]
fn shutdown_interrupts_an_incomplete_http_body() {
    assert_shutdown_interrupts(
        b"POST /__acacia_test/answer HTTP/1.1\r\nContent-Length: 8\r\n\r\n{",
        "browser.incomplete-body-close",
    );
}

fn assert_shutdown_interrupts(prefix: &[u8], case: &str) {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("index.html"), "<canvas></canvas>").unwrap();
    let (mut server, _control, url) = BrowserServer::start(root.path()).unwrap();
    let address = url.trim_start_matches("http://").trim_end_matches('/');
    let mut client = TcpStream::connect(address).unwrap();
    client.write_all(prefix).unwrap();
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
    let timer = acacia_benchmark_support::MeasurementTimer::start();
    server.close().unwrap();
    timer.finish(case);
    assert!(server.thread.is_none());
}

#[test]
fn request_reads_keep_partial_headers_and_bodies_between_cancellation_checks() {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    let mut client = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
    let (server, _) = listener.accept().unwrap();
    server
        .set_read_timeout(Some(Duration::from_millis(25)))
        .unwrap();
    let writer = std::thread::spawn(move || {
        for part in [
            &b"POST /__acacia_test/answer HTTP/1.1\r\nContent-Len"[..],
            &b"gth: 4\r\n\r\nab"[..],
            &b"cd"[..],
        ] {
            client.write_all(part).unwrap();
            std::thread::sleep(Duration::from_millis(100));
        }
    });
    let canceled = AtomicBool::new(false);
    let request = read_request(&server, &canceled).unwrap();
    assert_eq!(request.method, "POST");
    assert_eq!(request.path, "/__acacia_test/answer");
    assert_eq!(request.body, b"abcd");
    canceled.store(true, Ordering::Release);
    let failure = RequestReader {
        stream: &server,
        canceled: &canceled,
    }
    .read(&mut [0; 1])
    .unwrap_err();
    assert_eq!(failure.kind(), std::io::ErrorKind::ConnectionAborted);
    writer.join().unwrap();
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
