use super::*;

use acacia_editor::host::EditorHost;
use acacia_editor::protocol::dispatch_session_line;
use acacia_editor::session::EditorSession;

#[path = "../../../benches/support/control_shutdown.rs"]
mod shutdown_workload;

use shutdown_workload::round_trip;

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
fn starting_an_endpoint_preserves_existing_files_and_running_endpoints() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("control.sock");
    std::fs::write(&socket, "keep this file").unwrap();
    assert!(spawn(socket.clone(), |_, _| String::new()).is_err());
    assert_eq!(std::fs::read_to_string(&socket).unwrap(), "keep this file");
    std::fs::remove_file(&socket).unwrap();
    let guard = spawn(socket.clone(), |line, _| line.to_owned()).unwrap();
    assert!(spawn(socket.clone(), |_, _| String::new()).is_err());
    assert_eq!(round_trip(&socket, "still running"), "still running\n");
    drop(guard);
}

#[test]
fn a_stale_socket_can_be_reused() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("control.sock");
    drop(UnixListener::bind(&socket).unwrap());
    let guard = spawn(socket.clone(), |line, _| line.to_owned()).unwrap();
    assert_eq!(round_trip(&socket, "restarted"), "restarted\n");
    drop(guard);
}

#[test]
fn closing_an_endpoint_does_not_remove_a_replacement_at_its_path() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("control.sock");
    let guard = spawn(socket.clone(), |_, _| String::new()).unwrap();
    std::fs::remove_file(&socket).unwrap();
    std::fs::write(&socket, "replacement").unwrap();
    drop(guard);
    assert_eq!(std::fs::read_to_string(&socket).unwrap(), "replacement");
}

#[test]
fn dispatches_real_editor_commands_over_the_socket() {
    crate::initialize_editor_registry();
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
    assert!(!value["value"].is_null(), "expected a described route catalog");

    // A malformed line still gets an error reply (never a dropped connection).
    let bad = round_trip(&socket, "not json");
    let bad: serde_json::Value = serde_json::from_str(bad.trim()).unwrap();
    assert_eq!(bad["error"]["kind"], "InvalidArguments");

    drop(guard);
}

#[test]
fn dropping_guard_cancels_an_in_flight_handler_promptly() {
    let (completed, completion) = std::sync::mpsc::channel();
    let worker = std::thread::spawn(move || {
        shutdown_workload::PendingShutdown::new().finish(drop);
        let _ = completed.send(());
    });
    if matches!(
        completion.recv_timeout(Duration::from_secs(10)),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout)
    ) {
        panic!("shutdown did not cancel its in-flight handler before the correctness deadline");
    }
    worker.join().expect("shutdown correctness worker panicked");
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

fn connect(socket: &std::path::Path) -> UnixStream {
    let stream = UnixStream::connect(socket).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    stream
}

fn read_reply(stream: &UnixStream) -> String {
    let mut reply = String::new();
    BufReader::new(stream.try_clone().unwrap())
        .read_line(&mut reply)
        .unwrap();
    reply
}

fn exchange(stream: &mut UnixStream, request: &str) -> String {
    stream.write_all(format!("{request}\n").as_bytes()).unwrap();
    read_reply(stream)
}

#[test]
fn a_slow_request_does_not_hold_up_another_connection() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("concurrent.sock");
    let (entered_tx, entered) = std::sync::mpsc::channel();
    let (release, released) = std::sync::mpsc::channel::<()>();
    let entered_tx = std::sync::Mutex::new(entered_tx);
    let released = std::sync::Mutex::new(released);
    let guard = spawn(socket.clone(), move |line, _stop| {
        if line == "slow" {
            entered_tx.lock().unwrap().send(()).unwrap();
            let _ = released.lock().unwrap().recv_timeout(Duration::from_secs(5));
        }
        line.to_owned()
    })
    .unwrap();
    let mut slow = connect(&socket);
    slow.write_all(b"slow\n").unwrap();
    entered.recv_timeout(Duration::from_secs(5)).unwrap();

    assert_eq!(round_trip(&socket, "fast"), "fast\n");

    release.send(()).unwrap();
    assert_eq!(read_reply(&slow), "slow\n");
    drop(guard);
}

#[test]
fn a_connection_past_the_limit_is_refused_and_the_others_are_served() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("limited.sock");
    let limits = ControlLimits {
        max_connections: 2,
        ..ControlLimits::default()
    };
    let guard = spawn_with_limits(socket.clone(), limits, |line, _| line.to_owned()).unwrap();
    let mut first = connect(&socket);
    let mut second = connect(&socket);
    assert_eq!(exchange(&mut first, "one"), "one\n");
    assert_eq!(exchange(&mut second, "two"), "two\n");

    let refused = read_reply(&connect(&socket));
    let refused: serde_json::Value = serde_json::from_str(refused.trim()).unwrap();
    assert!(
        refused["error"]["message"]
            .as_str()
            .unwrap()
            .contains("already serving 2 connections"),
        "{refused}"
    );

    assert_eq!(exchange(&mut first, "still served"), "still served\n");
    drop(second);
    drop(guard);
}

#[test]
fn a_request_over_the_size_limit_is_refused_and_its_connection_closed() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("bounded.sock");
    let limits = ControlLimits {
        max_request_bytes: 8,
        ..ControlLimits::default()
    };
    let guard = spawn_with_limits(socket.clone(), limits, |line, _| line.to_owned()).unwrap();
    let mut stream = connect(&socket);
    assert_eq!(exchange(&mut stream, "12345678"), "12345678\n");

    let refused = exchange(&mut stream, "123456789");
    let refused: serde_json::Value = serde_json::from_str(refused.trim()).unwrap();
    assert!(
        refused["error"]["message"]
            .as_str()
            .unwrap()
            .contains("exceeds 8 bytes"),
        "{refused}"
    );
    let mut rest = String::new();
    assert_eq!(
        BufReader::new(stream).read_line(&mut rest).unwrap(),
        0,
        "the connection must close after an over-long request"
    );
    drop(guard);
}

#[test]
fn a_character_split_across_polls_arrives_whole() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("split.sock");
    let guard = spawn(socket.clone(), |line, _| line.to_owned()).unwrap();
    let mut stream = connect(&socket);
    let request = "caf\u{e9}".as_bytes();
    let (head, tail) = request.split_at(request.len() - 1);

    stream.write_all(head).unwrap();
    std::thread::sleep(POLL_INTERVAL * 2);
    stream.write_all(tail).unwrap();
    stream.write_all(b"\n").unwrap();

    assert_eq!(read_reply(&stream), "caf\u{e9}\n");
    drop(guard);
}

#[test]
fn write_response_returns_false_immediately_on_broken_pipe() {
    use std::os::unix::net::UnixStream;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};

    let (mut writer, reader) = UnixStream::pair().unwrap();
    drop(reader);
    let stop = Arc::new(AtomicBool::new(false));
    let timed_out = Arc::new(AtomicBool::new(false));
    let stop_thread = Arc::clone(&stop);
    let timed_out_thread = Arc::clone(&timed_out);
    let handle = std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_millis(100));
        timed_out_thread.store(true, Ordering::SeqCst);
        stop_thread.store(true, Ordering::SeqCst);
    });

    assert!(!write_response(&mut writer, b"hello\n", &stop));
    assert!(
        !timed_out.load(Ordering::SeqCst),
        "write_response must fail on BrokenPipe instead of retrying until stop"
    );
    handle.join().unwrap();
}
