use super::*;
use std::time::Instant;

fn http(address: &str, method: &str, path: &str, body: &[u8]) -> Vec<u8> {
    let mut stream = TcpStream::connect(address).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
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

/// A served bundle, the caller's end of its control channel and its address.
fn session() -> (tempfile::TempDir, BrowserServer, TcpStream, String) {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("index.html"), "<canvas></canvas>").unwrap();
    let (server, control, url) = BrowserServer::start(root.path()).unwrap();
    control.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    control.set_write_timeout(Some(Duration::from_secs(3))).unwrap();
    let address = url.trim_start_matches("http://").trim_end_matches('/').to_owned();
    (root, server, control, address)
}

/// The status of a response and its body.
fn status_and_body(response: &[u8]) -> (u16, String) {
    let response = std::str::from_utf8(response).unwrap();
    let (head, body) = response.split_once("\r\n\r\n").unwrap();
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    (status, body.to_owned())
}

fn next(address: &str) -> (u16, String) {
    status_and_body(&http(address, "GET", "/__acacia_test/next", &[]))
}

fn answer(address: &str, body: &[u8]) -> (u16, String) {
    status_and_body(&http(address, "POST", "/__acacia_test/answer", body))
}

/// The first response to `next` that is not empty, as the bridge asks for it.
fn next_arrived(address: &str) -> (u16, String) {
    loop {
        let response = next(address);
        if response.0 != 204 {
            return response;
        }
    }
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
globalThis.document = {};
globalThis.MutationObserver = class { observe() {} };
globalThis.location = {search: ''};
globalThis.fetch = async (url, options) => {
    if (url === '/__acacia_test/next') return {status: 200, text: async () => frames.shift()};
    // Slower than the answer: only waiting for it keeps the two in order.
    if (url === '/__acacia/console/') await new Promise(resolve => setTimeout(resolve, 20));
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
    .filter(post => post.url === '/__acacia/console/')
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
    let (_root, mut server, _control, address) = session();
    let served = ["/__acacia/console.js", "/__acacia_test/bridge.js"].map(|script| {
        let (status, body) = status_and_body(&http(&address, "GET", script, &[]));
        assert_eq!(status, 200, "{script}");
        body
    });
    run_js_module(&[PAGE, &served[0], &served[1], CHECK].concat());
    server.close().unwrap();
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
        .find("<script src=\"/__acacia/console.js\"></script>")
        .expect("the page loads the console script");
    let bridge = index.find("/__acacia_test/bridge.js").unwrap();
    assert!(console < bridge, "{index}");
    let script = String::from_utf8(http(address, "GET", "/__acacia/console.js", &[])).unwrap();
    assert!(script.starts_with("HTTP/1.1 200"), "{script}");
    assert!(script.contains("Content-Type: text/javascript"), "{script}");
    assert!(script.contains("__acaciaFlushConsole"), "{script}");
    server.close().unwrap();
}

#[test]
fn console_lines_are_kept_in_the_order_the_page_posted_them() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("index.html"), "<canvas></canvas>").unwrap();
    let (mut server, _control, url) = BrowserServer::start(root.path()).unwrap();
    let address = url.trim_start_matches("http://").trim_end_matches('/');
    let posts: [&[u8]; 2] = [
        br#"[{"level":"info","message":"first"},{"level":"error","message":"second"}]"#,
        br#"[{"level":"warning","message":"third"}]"#,
    ];
    for post in posts {
        let response = http(address, "POST", "/__acacia/console/", post);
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
    let response = http(address, "POST", "/__acacia/console/", b"not json");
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
fn console_text_up_to_the_bound_is_kept() {
    let mut console = Console::default();
    console.keep(vec![log("info", &"x".repeat(MAX_BYTES))]);
    assert_eq!(console.lines.len(), 1);
    assert_eq!(console.lines[0].message.len(), MAX_BYTES);
    console.keep(vec![log("info", "x")]);
    assert_eq!(
        levels_and_messages(&console.lines[1..]),
        [("warning", "browser console output truncated at 16 MiB")]
    );
}

fn post_console_line(address: &str, text: &str) {
    let body = format!(r#"[{{"level":"info","message":"{text}"}}]"#);
    let answer = status_and_body(&http(address, "POST", "/__acacia/console/", body.as_bytes()));
    assert_eq!(answer, (204, String::new()));
}

/// The level and the length of each line, since the lines of these tests are long.
fn levels_and_lengths(lines: &[TestLog]) -> Vec<(&str, usize)> {
    lines
        .iter()
        .map(|line| (line.level.as_str(), line.message.len()))
        .collect()
}

#[test]
fn the_console_bound_holds_for_the_session_however_often_its_lines_are_taken() {
    let (_root, mut server, _control, address) = session();
    let half = "x".repeat(MAX_BYTES / 2);
    for _ in 0..2 {
        post_console_line(&address, &half);
        assert_eq!(levels_and_lengths(&server.take_console()), [("info", half.len())]);
    }
    post_console_line(&address, "x");
    assert_eq!(
        levels_and_messages(&server.take_console()),
        [("warning", "browser console output truncated at 16 MiB")]
    );
    post_console_line(&address, "");
    assert!(server.take_console().is_empty());
    server.close().unwrap();
}

#[test]
fn console_text_dropped_before_it_was_taken_ends_the_console_of_the_session() {
    let (_root, mut server, _control, address) = session();
    let most = "x".repeat(MAX_BYTES - 64);
    post_console_line(&address, &most);
    post_console_line(&address, &"y".repeat(65));
    let lines = server.take_console();
    assert_eq!(levels_and_lengths(&lines[..1]), [("info", most.len())]);
    assert_eq!(
        levels_and_messages(&lines[1..]),
        [("warning", "browser console output truncated at 16 MiB")]
    );
    // There is room for it, but it would hide the gap before it.
    post_console_line(&address, "x");
    assert!(server.take_console().is_empty());
    server.close().unwrap();
}

#[test]
fn a_page_posts_its_lines_under_the_name_in_its_address() {
    const CHECK: &str = r#"
console.log('text');
await globalThis.__acaciaFlushConsole();
if (posts.length !== 1 || posts[0] !== '/__acacia/console/a%20web%2F1') {
    throw new Error(`the lines were posted to ${JSON.stringify(posts)}`);
}
"#;
    const PAGE: &str = r#"
const posts = [];
globalThis.document = {};
globalThis.MutationObserver = class { observe() {} };
globalThis.location = {search: '?net.connect=x%26page.name%3Dy&page.name=a%20web%2F1'};
globalThis.fetch = async url => { posts.push(url); };
"#;
    let console = PageConsole::new("page.name", [String::new()]);
    let script = console.answer("GET", "/__acacia/console.js", b"").unwrap();
    run_js_module(&[PAGE, &String::from_utf8(script.body).unwrap(), CHECK].concat());
}

#[test]
fn a_page_posts_the_error_it_shows_once_each_time_its_text_changes() {
    const PAGE: &str = r#"
const lines = [];
let error = null;
let changed;
globalThis.document = {getElementById: id => id === 'acacia-error' ? error : null};
globalThis.MutationObserver = class {
    constructor(callback) { changed = callback; }
    observe(target, {childList, subtree}) {
        if (target !== document || !childList || !subtree) throw new Error('the error can be anywhere in the page');
    }
};
globalThis.location = {search: ''};
globalThis.fetch = async (_, {body}) => { lines.push(...JSON.parse(body)); };
"#;
    const CHECK: &str = r#"
changed();
for (const textContent of ['', ' \n', 'no WebGPU', 'no WebGPU', 'device lost']) {
    error = {textContent};
    changed();
}
await globalThis.__acaciaFlushConsole();
const expected = [{level: 'failure', message: 'no WebGPU'}, {level: 'failure', message: 'device lost'}];
if (JSON.stringify(lines) !== JSON.stringify(expected)) {
    throw new Error(`the page posted ${JSON.stringify(lines)}`);
}
"#;
    let console = PageConsole::new("page", [String::new()]);
    let script = console.answer("GET", "/__acacia/console.js", b"").unwrap();
    run_js_module(&[PAGE, &String::from_utf8(script.body).unwrap(), CHECK].concat());
}

#[test]
fn a_bundle_without_an_index_is_refused() {
    let root = tempfile::tempdir().unwrap();
    let error = BrowserServer::start(root.path()).err().unwrap();
    assert_eq!(error, "browser test bundle has no index.html");
}

#[test]
fn each_route_answers_only_its_own_method() {
    let (_root, mut server, _control, address) = session();
    for (method, path, status) in [
        ("POST", "/__acacia_test/next", 405),
        ("GET", "/__acacia_test/answer", 404),
        ("GET", "/__acacia/console/", 404),
        ("POST", "/__acacia/console.js", 405),
        ("POST", "/__acacia_test/bridge.js", 405),
    ] {
        let response = status_and_body(&http(&address, method, path, &[]));
        assert_eq!(response.0, status, "{method} {path}");
    }
    server.close().unwrap();
}

#[test]
fn a_page_with_no_request_waits_and_is_told_to_ask_again() {
    let (_root, mut server, _control, address) = session();
    let asked = Instant::now();
    assert_eq!(next(&address), (204, String::new()));
    // A socket's timeout may end a clock tick early.
    assert!(asked.elapsed() >= REQUEST_WAIT / 2);
    server.close().unwrap();
}

#[test]
fn a_request_in_pieces_is_given_whole_to_the_page_that_asks_when_it_ends() {
    let (_root, mut server, mut control, address) = session();
    control.write_all(b"{\"id\":1,").unwrap();
    assert_eq!(next(&address), (204, String::new()));
    control.write_all(b"\"request\":\"Shutdown\"}\n{\"id\":2}\n").unwrap();
    assert_eq!(
        next(&address),
        (200, "{\"id\":1,\"request\":\"Shutdown\"}\n".to_owned())
    );
    assert_eq!(next(&address), (200, "{\"id\":2}\n".to_owned()));
    server.close().unwrap();
}

#[test]
fn one_waiting_request_goes_whole_to_one_of_two_pages() {
    let (_root, mut server, mut control, address) = session();
    // More than one read of the channel, and less than its socket holds unread.
    let request = format!("{}\n", "x".repeat(32 * 1024));
    control.write_all(request.as_bytes()).unwrap();
    let mut responses = std::thread::scope(|scope| {
        [(); 2]
            .map(|()| scope.spawn(|| next(&address)))
            .map(|page| page.join().unwrap())
    });
    responses.sort();
    assert_eq!(responses, [(200, request), (204, String::new())]);
    server.close().unwrap();
}

#[test]
fn an_answer_passes_a_page_that_waits_for_a_request() {
    let (_root, mut server, control, address) = session();
    // What a waiting `next` holds, for longer than one waits.
    let waiting = lock(&server.session.requests);
    assert_eq!(answer(&address, b"{\"id\":1}"), (204, String::new()));
    let mut line = String::new();
    BufReader::new(control).read_line(&mut line).unwrap();
    assert_eq!(line, "{\"id\":1}\n");
    drop(waiting);
    server.close().unwrap();
}

#[test]
fn two_answers_at_once_reach_the_control_channel_one_after_the_other() {
    let (_root, mut server, control, address) = session();
    // More than the sockets hold, so that one write is many.
    let answers = ["a", "b"].map(|letter| letter.repeat(8 * 1024 * 1024));
    let mut lines = std::thread::scope(|scope| {
        let address = &address;
        let pages = answers
            .each_ref()
            .map(|body| scope.spawn(move || answer(address, body.as_bytes())));
        let mut control = BufReader::new(control);
        let lines = [(); 2].map(|()| {
            let mut line = String::new();
            control.read_line(&mut line).unwrap();
            line
        });
        for page in pages {
            assert_eq!(page.join().unwrap(), (204, String::new()));
        }
        lines
    });
    lines.sort();
    for (line, body) in lines.iter().zip(&answers) {
        assert!(
            line.strip_suffix('\n') == Some(body.as_str()),
            "an answer did not arrive whole"
        );
    }
    server.close().unwrap();
}

#[test]
fn a_control_channel_that_closes_early_fails_the_session() {
    let (_root, mut server, control, address) = session();
    drop(control);
    let closed = "browser test control channel closed".to_owned();
    assert_eq!(next(&address), (500, closed.clone()));
    assert_eq!(answer(&address, b"{}"), (500, closed.clone()));
    assert_eq!(server.close(), Err(closed));
    assert_eq!(server.close(), Ok(()));
}

#[test]
fn an_answer_the_control_channel_cannot_take_fails_the_session() {
    let (_root, mut server, _control, address) = session();
    lock(&server.session.answers).shutdown(Shutdown::Write).unwrap();
    let (status, failure) = answer(&address, b"{}");
    assert_eq!(status, 500);
    assert_eq!(next(&address), (500, failure.clone()));
    assert_eq!(server.close(), Err(failure));
}

#[test]
fn a_request_of_the_limit_is_given_and_a_longer_one_fails_the_session() {
    let (_root, mut server, mut control, address) = session();
    let request = format!("{}\n", "x".repeat(MAX_BYTES - 1));
    std::thread::scope(|scope| {
        let page = scope.spawn(|| next_arrived(&address));
        control.write_all(request.as_bytes()).unwrap();
        assert!(
            page.join().unwrap() == (200, request),
            "a request of the limit did not arrive whole"
        );
        let page = scope.spawn(|| next_arrived(&address));
        control.write_all(&vec![b'x'; MAX_BYTES + 1]).unwrap();
        let exceeded = "browser test request exceeds 16 MiB".to_owned();
        assert_eq!(page.join().unwrap(), (500, exceeded.clone()));
        assert_eq!(answer(&address, b"{}"), (500, exceeded.clone()));
        assert_eq!(server.close(), Err(exceeded));
    });
}

#[test]
fn closing_ends_the_wait_of_every_page_without_a_failure() {
    let (_root, mut server, _control, address) = session();
    // The pages wait in turn, so together they would hold the server for two seconds.
    let pages = [(); 10].map(|()| {
        let mut page = TcpStream::connect(&address).unwrap();
        page.write_all(b"GET /__acacia_test/next HTTP/1.1\r\n\r\n").unwrap();
        page
    });
    // Connections are accepted in order, so all of those are open by now.
    assert!(http(&address, "GET", "/", &[]).starts_with(b"HTTP/1.1 200"));
    let started = Instant::now();
    server.close().unwrap();
    assert!(started.elapsed() < Duration::from_secs(1));
    drop(pages);
}

#[test]
fn shutdown_interrupts_an_idle_connection() {
    assert_shutdown_interrupts(b"");
}

#[test]
fn shutdown_interrupts_an_incomplete_http_request() {
    assert_shutdown_interrupts(b"GET / HTTP/1.1\r\nHost:");
}

#[test]
fn shutdown_interrupts_an_incomplete_http_body() {
    assert_shutdown_interrupts(b"POST /__acacia_test/answer HTTP/1.1\r\nContent-Length: 8\r\n\r\n{");
}

fn assert_shutdown_interrupts(prefix: &[u8]) {
    let (_root, mut server, _control, address) = session();
    let mut client = TcpStream::connect(&address).unwrap();
    client.write_all(prefix).unwrap();
    // Connections are accepted in order, so that one is open by now.
    assert!(http(&address, "GET", "/", &[]).starts_with(b"HTTP/1.1 200"));
    let started = Instant::now();
    server.close().unwrap();
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[test]
fn managed_runtime_probe_returns_get_headers_without_a_body() {
    let root = tempfile::tempdir().unwrap();
    std::fs::write(root.path().join("index.html"), "<canvas></canvas>").unwrap();
    std::fs::create_dir(root.path().join("scripts")).unwrap();
    std::fs::write(root.path().join("scripts/dotnet.boot.js"), "export default {};").unwrap();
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
    control.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    let address = url.trim_start_matches("http://").trim_end_matches('/');
    let index = String::from_utf8(http(address, "GET", "/", &[])).unwrap();
    assert!(index.contains("Cross-Origin-Embedder-Policy: require-corp"));
    assert!(index.contains("/__acacia_test/bridge.js"));
    assert!(
        String::from_utf8(http(address, "GET", "/%2e%2e/escape", &[]))
            .unwrap()
            .starts_with("HTTP/1.1 403")
    );
    control.write_all(b"{\"id\":7,\"request\":\"Shutdown\"}\n").unwrap();
    let request = http(address, "GET", "/__acacia_test/next", &[]);
    assert!(request.ends_with(b"{\"id\":7,\"request\":\"Shutdown\"}\n"));
    let reply = b"{\"id\":7,\"response\":{\"Stopped\":{\"Ok\":null}}}";
    assert!(http(address, "POST", "/__acacia_test/answer", reply).starts_with(b"HTTP/1.1 204"));
    let mut response = String::new();
    BufReader::new(control).read_line(&mut response).unwrap();
    assert_eq!(response.trim_end().as_bytes(), reply);
    server.close().unwrap();
}
