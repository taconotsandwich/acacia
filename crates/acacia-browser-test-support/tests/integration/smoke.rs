//! The pinned browser drives a page this test serves on loopback, and no
//! Chrome process outlives its `Browser`, whether the test passes or panics.

use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    panic::{self, AssertUnwindSafe},
    path::Path,
    process::{self, Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use acacia_browser_test_support::{chrome_for_testing, version, Browser, Launch, Missing};
use serde_json::json;

const INIT_SCRIPT: &str = "globalThis.smokeOrder = ['init'];";

const PAGE: &str = r#"<!doctype html>
<html>
<head><meta charset="utf-8"><title>browser smoke</title></head>
<body>
<button id="target" style="position: absolute; left: 200px; top: 150px; width: 120px; height: 60px">target</button>
<script>
globalThis.smokeOrder = (globalThis.smokeOrder ?? []).concat('page');
globalThis.smokeActivationAtLoad = navigator.userActivation.hasBeenActive;
console.log('smoke console', 42);
document.getElementById('target').addEventListener('click', (event) => {
  globalThis.smokeClick = { isTrusted: event.isTrusted };
});
setTimeout(() => { throw new Error('smoke exception'); });
setTimeout(() => { globalThis.smokeThrown = true; });
</script>
</body>
</html>
"#;

const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
const WAIT: Duration = Duration::from_secs(30);

#[test]
fn the_pinned_browser_drives_a_loopback_page_and_leaves_nothing_running() {
    let chrome = match chrome_for_testing() {
        Ok(chrome) => chrome,
        Err(missing @ Missing::NotConfigured) => {
            println!("browser smoke: not run, {missing}");
            return;
        }
        Err(missing) => panic!("{missing}"),
    };
    let url = serve(PAGE);
    let evidence = Path::new(env!("CARGO_TARGET_TMPDIR")).join("browser-smoke");
    let passing = evidence.join("passing");
    let failing = evidence.join("failing");
    for folder in [&passing, &failing] {
        if folder.exists() {
            fs::remove_dir_all(folder).unwrap();
        }
    }
    fs::create_dir_all(&evidence).unwrap();

    let mut browser = Browser::launch(
        &chrome,
        Launch {
            init_script: Some(INIT_SCRIPT),
            evidence: Some(&passing),
            ..Launch::default()
        },
    );
    assert!(
        browser.product().contains(version()),
        "{}",
        browser.product()
    );
    let processes = descendants();
    assert!(
        !processes.is_empty(),
        "the browser is not a child of the test"
    );

    browser.navigate(&url);
    browser.wait_for("globalThis.smokeThrown === true", WAIT);
    assert_eq!(
        browser.evaluate("globalThis.smokeOrder"),
        json!(["init", "page"])
    );
    assert_eq!(browser.evaluate("isSecureContext"), json!(true));
    assert_eq!(browser.evaluate("Promise.resolve(6 * 7)"), json!(42));
    let console = browser.console();
    assert!(
        console.iter().any(|line| line == "log: smoke console 42"),
        "{console:?}"
    );
    let errors = browser.errors();
    assert!(
        errors.iter().any(|error| error.contains("smoke exception")),
        "{errors:?}"
    );

    assert_eq!(
        browser.evaluate("globalThis.smokeActivationAtLoad"),
        json!(false)
    );
    assert_eq!(
        browser.evaluate("navigator.userActivation.hasBeenActive"),
        json!(false),
        "evaluating gave the page a user activation"
    );
    browser.click("#target");
    browser.wait_for("globalThis.smokeClick !== undefined", WAIT);
    assert_eq!(
        browser.evaluate("globalThis.smokeClick"),
        json!({ "isTrusted": true })
    );
    assert_eq!(
        browser.evaluate("navigator.userActivation.hasBeenActive"),
        json!(true)
    );

    let screenshot = evidence.join("smoke.png");
    browser.screenshot(&screenshot);
    assert!(fs::read(&screenshot).unwrap().starts_with(PNG_SIGNATURE));

    drop(browser);
    assert_gone(&processes);
    assert!(!passing.exists(), "a passing test left evidence");

    let mut processes = Vec::new();
    let unwound = panic::catch_unwind(AssertUnwindSafe(|| {
        let mut browser = Browser::launch(
            &chrome,
            Launch {
                evidence: Some(&failing),
                ..Launch::default()
            },
        );
        processes = descendants();
        browser.navigate(&url);
        browser.wait_for("globalThis.smokeThrown === true", WAIT);
        panic!("browser smoke: a deliberate failure, to leave evidence");
    }));
    assert!(unwound.is_err());
    assert_gone(&processes);
    let logged = |name: &str| fs::read_to_string(failing.join(name)).unwrap();
    assert!(logged("console.log").contains("log: smoke console 42\n"));
    assert!(logged("errors.log").contains("smoke exception"));
    assert!(failing.join("protocol.log").is_file());
    assert!(fs::read(failing.join("failed.png"))
        .unwrap()
        .starts_with(PNG_SIGNATURE));
}

// Serves `page` at / until the test process ends. Each connection gets its own
// thread, so a connection the browser opens speculatively blocks nothing.
fn serve(page: &'static str) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").expect("bind a loopback port");
    let address = listener.local_addr().unwrap();
    thread::spawn(move || {
        for stream in listener.incoming().flatten() {
            thread::spawn(move || respond(stream, page));
        }
    });
    format!("http://{address}/")
}

fn respond(mut stream: TcpStream, page: &str) {
    let mut reader = BufReader::new(&stream);
    let mut request = String::new();
    if reader.read_line(&mut request).is_err() {
        return;
    }
    let mut header = String::new();
    while matches!(reader.read_line(&mut header), Ok(read) if read > 2) {
        header.clear();
    }
    let (status, body) = if request.starts_with("GET / ") {
        ("200 OK", page)
    } else {
        ("404 Not Found", "")
    };
    let _ = write!(
        stream,
        "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
}

#[derive(Clone)]
struct Process {
    pid: u32,
    parent: u32,
    command: String,
}

// Every process descending from this test, which runs nothing but browsers.
fn descendants() -> Vec<Process> {
    let table = processes();
    let mut found = Vec::new();
    let mut parents = vec![process::id()];
    while let Some(parent) = parents.pop() {
        for child in table.iter().filter(|process| process.parent == parent) {
            parents.push(child.pid);
            found.push(child.clone());
        }
    }
    found
}

// Waits until no process in `browser` is left, not even one whose parent's
// exit handed it to init, and none descends from this test any more.
fn assert_gone(browser: &[Process]) {
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        let mut left = descendants();
        left.extend(
            processes()
                .into_iter()
                .filter(|process| browser.iter().any(|gone| gone.pid == process.pid)),
        );
        if left.is_empty() {
            return;
        }
        if Instant::now() >= deadline {
            let left: Vec<String> = left
                .iter()
                .map(|process| format!("{} {}", process.pid, process.command))
                .collect();
            panic!("browser processes outlived their Browser: {left:#?}");
        }
        thread::sleep(Duration::from_millis(100));
    }
}

// Every process on the host, but not the `ps` that lists them.
fn processes() -> Vec<Process> {
    let ps = Command::new("ps")
        .args(["-A", "-o", "pid=,ppid=,command="])
        .stdout(Stdio::piped())
        .spawn()
        .expect("run ps");
    let lister = ps.id();
    let output = ps.wait_with_output().unwrap();
    assert!(output.status.success(), "ps: {}", output.status);
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| {
            let mut fields = line.split_whitespace();
            let pid = fields.next()?.parse().ok()?;
            let parent = fields.next()?.parse().ok()?;
            let command = fields.collect::<Vec<_>>().join(" ");
            Some(Process {
                pid,
                parent,
                command,
            })
        })
        .filter(|process| process.pid != lister)
        .collect()
}
