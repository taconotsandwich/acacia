use std::{
    env,
    ffi::OsString,
    fs,
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    panic,
    path::{Path, PathBuf},
    sync::{
        Arc,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    thread,
    time::{Duration, Instant},
};

#[path = "../product_harness/client_ready.rs"]
mod client_ready;
#[allow(dead_code)]
#[path = "../product_harness/http.rs"]
mod http;
use super::process;

use client_ready::{CLIENT_READY_MARKER, wait_for_clients_ready_and_release, wait_for_connection_count};
use process::ProcessGuard;

const HELPER_ENV: &str = "ACACIA_TEST_CLIENT_READY_HELPER";
const HELPER_PORT_ENV: &str = "ACACIA_TEST_HTTP_PORT";
const HELPER_BOOT_DELAY_ENV: &str = "ACACIA_TEST_BOOT_DELAY_MS";
const HELPER_GATE_ENV: &str = "ACACIA_CONFORMANCE_CONNECT_GATE_FILE";

struct MockServer {
    port: u16,
    pre_gate_connects: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    handle: Option<thread::JoinHandle<()>>,
}

impl MockServer {
    fn start(gate_path: PathBuf) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").expect("bind mock conformance http server");
        let port = listener.local_addr().expect("mock server local addr").port();
        let opened = Arc::new(AtomicU64::new(0));
        let pre_gate_connects = Arc::new(AtomicU64::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let thread_opened = Arc::clone(&opened);
        let thread_pre_gate = Arc::clone(&pre_gate_connects);
        let thread_stop = Arc::clone(&stop);

        let handle = thread::spawn(move || {
            while !thread_stop.load(Ordering::Acquire) {
                let Ok((mut stream, _)) = listener.accept() else {
                    break;
                };
                if thread_stop.load(Ordering::Acquire) {
                    break;
                }
                let mut buffer = [0_u8; 1024];
                let bytes = stream.read(&mut buffer).unwrap_or(0);
                let request = String::from_utf8_lossy(&buffer[..bytes]);
                let body = if request.starts_with("POST /connect ") {
                    if !gate_path.exists() {
                        thread_pre_gate.fetch_add(1, Ordering::AcqRel);
                    }
                    thread_opened.fetch_add(1, Ordering::AcqRel);
                    "{}".to_string()
                } else {
                    let count = thread_opened.load(Ordering::Acquire);
                    format!("{{\"ActiveConnections\":{count},\"ConnectionsOpened\":{count},\"ConnectionsClosed\":0}}")
                };
                let response = format!(
                    concat!(
                        "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\n",
                        "Content-Length: {}\r\nConnection: close\r\n\r\n{}",
                    ),
                    body.len(),
                    body
                );
                let _ = stream.write_all(response.as_bytes());
                let _ = stream.flush();
            }
        });

        Self {
            port,
            pre_gate_connects,
            stop,
            handle: Some(handle),
        }
    }

    fn pre_gate_connects(&self) -> u64 {
        self.pre_gate_connects.load(Ordering::Acquire)
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(handle) = self.handle.take() {
            let _ = handle.join();
        }
    }
}

fn spawn_helper_client(
    log_dir: &Path,
    log_name: &str,
    mode: &str,
    http_port: u16,
    boot_delay_ms: u64,
    connect_gate: &Path,
) -> ProcessGuard {
    let exe = env::current_exe().expect("current test executable");
    let working_dir = exe.parent().expect("test executable parent");
    let arguments = [
        OsString::from("net_impairment_readiness::child_helper"),
        OsString::from("--exact"),
        OsString::from("--nocapture"),
    ];
    let variables = [
        (HELPER_ENV, mode.to_string()),
        (HELPER_PORT_ENV, http_port.to_string()),
        (HELPER_BOOT_DELAY_ENV, boot_delay_ms.to_string()),
        (HELPER_GATE_ENV, connect_gate.display().to_string()),
    ];
    ProcessGuard::spawn_with_args(&exe, &arguments, working_dir, log_dir, log_name, &variables)
}

#[test]
fn child_helper() {
    let Ok(mode) = env::var(HELPER_ENV) else {
        return;
    };
    if mode == "fail_early" {
        std::process::exit(2);
    }

    let delay_ms: u64 = env::var(HELPER_BOOT_DELAY_ENV)
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(0);
    if delay_ms > 0 {
        thread::sleep(Duration::from_millis(delay_ms));
    }

    println!("{CLIENT_READY_MARKER}test");
    let _ = std::io::stdout().flush();

    if let Ok(gate_file) = env::var(HELPER_GATE_ENV)
        && !gate_file.is_empty()
    {
        let gate_path = Path::new(&gate_file);
        let deadline = Instant::now() + Duration::from_secs(10);
        while !gate_path.exists() {
            assert!(
                Instant::now() < deadline,
                "timed out waiting for connect gate {}",
                gate_path.display()
            );
            thread::sleep(Duration::from_millis(10));
        }
    }

    let port: u16 = env::var(HELPER_PORT_ENV)
        .expect("helper http port")
        .parse()
        .expect("parse helper http port");
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect to mock http server");
    stream
        .write_all(b"POST /connect HTTP/1.1\r\nHost: 127.0.0.1\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
        .expect("send /connect");
    let _ = stream.flush();
    let mut response = [0_u8; 256];
    let _ = stream.read(&mut response);
    thread::sleep(Duration::from_secs(30));
}

#[test]
fn connect_gate_opens_only_after_every_client_is_ready() {
    let temp = tempfile::tempdir().expect("temp dir");
    let connect_gate = temp.path().join("connect-gate");
    let server = MockServer::start(connect_gate.clone());
    let state_timeout = Duration::from_secs(15);
    let slow_boot_ms = 350;

    let mut clients = vec![
        spawn_helper_client(
            temp.path(),
            "client-1",
            "boot_and_connect",
            server.port,
            0,
            &connect_gate,
        ),
        spawn_helper_client(
            temp.path(),
            "client-2",
            "boot_and_connect",
            server.port,
            slow_boot_ms,
            &connect_gate,
        ),
    ];

    let started = Instant::now();
    wait_for_clients_ready_and_release(
        &mut clients,
        None,
        CLIENT_READY_MARKER,
        &connect_gate,
        Duration::from_secs(5),
    );
    let ready_elapsed = started.elapsed();
    assert!(
        ready_elapsed >= Duration::from_millis(slow_boot_ms),
        "connect gate was released after {ready_elapsed:?} before slow client finished booting"
    );
    assert!(
        connect_gate.exists(),
        "connect gate must exist once all clients are ready"
    );
    for client in &clients {
        let stdout = fs::read_to_string(&client.stdout_path).expect("read client stdout");
        assert!(
            stdout.lines().any(|line| line.starts_with(CLIENT_READY_MARKER)),
            "client pid {} missed ready marker before release:\n{stdout}",
            client.pid()
        );
    }
    assert_eq!(
        server.pre_gate_connects(),
        0,
        "client connected before connect gate existed"
    );

    let state = wait_for_connection_count(None, &mut clients, server.port, 2, state_timeout);
    assert_eq!(state["ActiveConnections"].as_u64(), Some(2));
    assert_eq!(
        server.pre_gate_connects(),
        0,
        "client connected before connect gate existed"
    );
}

#[test]
fn exiting_client_before_ready_fails_fast() {
    let temp = tempfile::tempdir().expect("temp dir");
    let connect_gate = temp.path().join("connect-gate");
    let server = MockServer::start(connect_gate.clone());
    let mut clients = vec![spawn_helper_client(
        temp.path(),
        "failing-client",
        "fail_early",
        server.port,
        0,
        &connect_gate,
    )];

    let outcome = panic::catch_unwind(panic::AssertUnwindSafe(|| {
        wait_for_clients_ready_and_release(
            &mut clients,
            None,
            CLIENT_READY_MARKER,
            &connect_gate,
            Duration::from_secs(10),
        );
    }));

    let payload = outcome.expect_err("early client exit must panic");
    let message = payload
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| payload.downcast_ref::<&'static str>().copied())
        .unwrap_or("");
    assert!(
        message.contains("exited with") && message.contains("before printing ready marker"),
        "unexpected panic payload: {message}"
    );
    assert!(
        !connect_gate.exists(),
        "connect gate must stay closed when a client crashes"
    );
}
