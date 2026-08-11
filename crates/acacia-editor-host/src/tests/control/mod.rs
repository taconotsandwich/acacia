use super::*;

use acacia_editor::host::EditorHost;
use acacia_editor::protocol::dispatch_session_line;
use acacia_editor::session::EditorSession;

fn round_trip(socket: &PathBuf, request: &str) -> String {
    let mut stream = UnixStream::connect(socket).unwrap();
    stream.write_all(format!("{request}\n").as_bytes()).unwrap();
    stream.flush().unwrap();
    let mut reader = BufReader::new(stream);
    let mut reply = String::new();
    reader.read_line(&mut reply).unwrap();
    reply
}

#[test]
fn serves_ndjson_lines_with_the_injected_handler() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("ctl.sock");
    let guard = spawn(socket.clone(), |line, _stop| format!("echo:{line}")).unwrap();

    assert_eq!(round_trip(&socket, "hello"), "echo:hello\n");
    assert_eq!(round_trip(&socket, "world"), "echo:world\n");

    drop(guard);
    // The socket file is removed on shutdown.
    assert!(!socket.exists());
}

#[test]
fn dispatches_real_editor_commands_over_the_socket() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("editor.sock");
    // Dispatch each request against a fresh pair on the worker thread. Production
    // reaches its single window-bound pair through UI-thread storage instead.
    // This proves the socket framing and shared codec produce correct responses;
    // cross-request persistence is covered by the CLI session test.
    let guard = spawn(socket.clone(), |line, _stop| {
        let host = EditorHost::new();
        let mut session = EditorSession::new();
        dispatch_session_line(&host, &mut session, line).json
    })
    .unwrap();

    // A route that needs no open project: the route catalog self-description.
    let reply = round_trip(
        &socket,
        r#"{"api":"Acacia.Editor.Headless.DescribeRoutes","arguments":{}}"#,
    );
    let value: serde_json::Value = serde_json::from_str(reply.trim()).unwrap();
    assert!(value["error"].is_null(), "unexpected error: {value}");
    assert!(
        !value["value"].is_null(),
        "expected a described route catalog"
    );

    // A malformed line still gets an error reply (never a dropped connection).
    let bad = round_trip(&socket, "not json");
    let bad: serde_json::Value = serde_json::from_str(bad.trim()).unwrap();
    assert_eq!(bad["error"]["kind"], "InvalidArguments");

    drop(guard);
}

#[test]
fn dropping_guard_cancels_an_in_flight_handler_promptly() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("cancel.sock");
    let entered = Arc::new(AtomicBool::new(false));
    let guard = spawn(socket.clone(), {
        let entered = Arc::clone(&entered);
        move |_line, stop| {
            entered.store(true, Ordering::SeqCst);
            while !stop.load(Ordering::SeqCst) {
                std::thread::park_timeout(Duration::from_millis(5));
            }
            "cancelled".to_string()
        }
    })
    .unwrap();
    let client = std::thread::spawn({
        let socket = socket.clone();
        move || round_trip(&socket, "wait")
    });
    let deadline = std::time::Instant::now() + Duration::from_secs(1);
    while !entered.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
        std::thread::yield_now();
    }
    assert!(entered.load(Ordering::SeqCst));

    let started = std::time::Instant::now();
    drop(guard);
    assert!(
        started.elapsed() < Duration::from_millis(500),
        "shutdown waited {:?}",
        started.elapsed()
    );
    assert_eq!(client.join().unwrap(), "");
}

#[test]
fn dropping_guard_cancels_a_response_to_a_non_reading_client() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("non-reading.sock");
    let entered = Arc::new(AtomicBool::new(false));
    let guard = spawn(socket.clone(), {
        let entered = Arc::clone(&entered);
        move |_line, _stop| {
            let reply = "x".repeat(8 * 1024 * 1024);
            entered.store(true, Ordering::SeqCst);
            reply
        }
    })
    .unwrap();
    let mut client = UnixStream::connect(&socket).unwrap();
    client.write_all(b"fill\n").unwrap();
    client.flush().unwrap();

    let deadline = std::time::Instant::now() + Duration::from_secs(1);
    while !entered.load(Ordering::SeqCst) && std::time::Instant::now() < deadline {
        std::thread::yield_now();
    }
    assert!(entered.load(Ordering::SeqCst));
    std::thread::sleep(Duration::from_millis(50));

    let (dropped_tx, dropped_rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        drop(guard);
        let _ = dropped_tx.send(());
    });
    dropped_rx
        .recv_timeout(Duration::from_millis(500))
        .expect("shutdown stayed blocked on a non-reading client");
    assert!(!socket.exists());
}
