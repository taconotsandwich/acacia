use super::*;
use acacia_editor_protocol::{decode_response, encode_request, routes::api};
use std::{
    io::{BufRead, BufReader, Write},
    os::unix::net::UnixStream,
};

fn exchange(stream: &mut UnixStream, request: EditorHostRequest) -> EditorHostResponse {
    writeln!(stream, "{}", encode_request(&request).unwrap()).unwrap();
    let mut line = String::new();
    BufReader::new(stream).read_line(&mut line).unwrap();
    decode_response(&line).unwrap()
}

#[test]
fn the_socket_changes_the_running_session_and_cleans_up_on_drop() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("editor.sock");
    let thread =
        SessionThread::spawn_services(|| EditorServices::headless(EditorSession::new()).map_err(Into::into)).unwrap();
    let handle = thread.handle();
    let server = handle.start_control(path.clone()).unwrap();
    let mut stream = UnixStream::connect(&path).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let before = handle.version();
    let submitted = exchange(
        &mut stream,
        acacia_editor_protocol::agentic::request(
            api::AGENTIC_RUN,
            serde_json::json!({ "operation": api::EDITOR_SESSION_SCRIPTING_LOCK_SCRIPT_RELOAD }),
        )
        .unwrap(),
    );
    assert!(submitted.is_success(), "{submitted:?}");
    let id = serde_json::to_value(submitted.value).unwrap()["jobId"].clone();
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        let observed = exchange(
            &mut stream,
            acacia_editor_protocol::agentic::request(api::AGENTIC_OBSERVE, serde_json::json!({ "jobId": id })).unwrap(),
        );
        assert!(observed.is_success(), "{observed:?}");
        let job = serde_json::to_value(observed.value).unwrap()["job"].clone();
        if job["status"] == "succeeded" {
            break;
        }
        assert!(matches!(job["status"].as_str(), Some("queued" | "running")), "{job}");
        assert!(std::time::Instant::now() < deadline, "{job}");
        std::thread::sleep(Duration::from_millis(5));
    }
    assert!(handle.version() > before);
    let request = EditorHostRequest::new(api::EDITOR_SESSION_SCRIPTING_SCRIPT_RELOAD_STATE);
    let state = handle.dispatch(request);
    assert!(state.is_success(), "{state:?}");
    assert_eq!(serde_json::to_value(state.value).unwrap()["locked"], true);
    drop(server);
    assert!(!path.exists());
    thread.stop().unwrap();
}

#[test]
fn the_editor_record_names_the_socket_while_it_answers() {
    use acacia_editor_protocol::editor_lock::{EditorEndpoint, EditorPresence, HostMode, find_editor};

    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project = temp.path().join("game");
    std::fs::create_dir(&project).unwrap();
    let path = temp.path().join("editor.sock");
    let presence = EditorPresence::open(&project, HostMode::Headless).unwrap();
    let thread = SessionThread::spawn_services(move || {
        let mut session = EditorSession::new();
        session.set_project_lock(acacia_editor::project::ProjectLock::of(presence));
        EditorServices::headless(session).map_err(Into::into)
    })
    .unwrap();
    let handle = thread.handle();
    let record = || {
        find_editor(&project)
            .unwrap()
            .expect("the session holds the lock")
            .record
            .unwrap()
    };
    assert_eq!(record().endpoint, None);

    let server = handle.start_control(path.clone()).unwrap();
    let mut stream = UnixStream::connect(&path).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let status = exchange(
        &mut stream,
        acacia_editor_protocol::agentic::request(
            api::AGENTIC_RUN,
            serde_json::json!({ "operation": api::EDITOR_SESSION_STATUS }),
        )
        .unwrap(),
    );
    let session = serde_json::to_value(status.value).unwrap()["result"]["value"]["session"]
        .as_str()
        .unwrap()
        .to_owned();
    assert_eq!(
        record().endpoint,
        Some(EditorEndpoint {
            session,
            socket: path.clone()
        })
    );

    drop(stream);
    drop(server);
    assert_eq!(record().endpoint, None);
    thread.stop().unwrap();
    assert_eq!(find_editor(&project).unwrap(), None);
}

#[test]
fn a_cancelled_queued_request_does_not_mutate_the_session() {
    crate::initialize_editor_registry();
    let thread = SessionThread::spawn(EditorSession::new).unwrap();
    let handle = thread.handle();
    let (started, running) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let slow = std::thread::spawn({
        let handle = handle.clone();
        move || {
            handle.with_session(move |_| {
                started.send(()).unwrap();
                released.recv().unwrap();
            })
        }
    });
    running.recv_timeout(Duration::from_secs(5)).unwrap();
    let line = encode_request(&EditorHostRequest::new(
        api::EDITOR_SESSION_SCRIPTING_LOCK_SCRIPT_RELOAD,
    ))
    .unwrap();
    let response = acacia_editor_protocol::control::dispatch::dispatch_request(
        &line,
        &std::sync::atomic::AtomicBool::new(false),
        Duration::from_millis(10),
        |request| handle.post_control(request),
    );
    assert!(response.contains("queued request cancelled"));
    release.send(()).unwrap();
    slow.join().unwrap();
    handle.with_session(|_| ()).unwrap();
    let response = handle.dispatch(EditorHostRequest::new(
        api::EDITOR_SESSION_SCRIPTING_SCRIPT_RELOAD_STATE,
    ));
    let acacia_editor_protocol::EditorHostValue::Object(fields) =
        response.value.unwrap_or(acacia_editor_protocol::EditorHostValue::Null)
    else {
        unreachable!()
    };
    assert_eq!(fields["locked"].as_bool(), Some(false));
    thread.stop().unwrap();
}

#[test]
fn a_plain_query_over_the_socket_is_rejected_while_the_session_thread_is_busy() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("editor.sock");
    let thread = SessionThread::spawn(EditorSession::new).unwrap();
    let handle = thread.handle();
    let server = handle.start_control(path.clone()).unwrap();
    let (started, running) = mpsc::channel();
    let (release, released) = mpsc::channel::<()>();
    let busy = std::thread::spawn({
        let handle = handle.clone();
        move || {
            handle.with_session(move |_| {
                started.send(()).unwrap();
                released.recv().unwrap();
            })
        }
    });
    running.recv_timeout(Duration::from_secs(5)).unwrap();
    let mut stream = UnixStream::connect(&path).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();

    let request = EditorHostRequest::new(api::EDITOR_SESSION_SCRIPTING_SCRIPT_RELOAD_STATE);
    let rejected = exchange(&mut stream, request.clone());
    assert!(!rejected.is_success(), "{rejected:?}");
    let error = rejected.error.expect("plain socket query must fail");
    assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments);
    assert!(error.message.contains(api::AGENTIC_RUN), "{}", error.message);
    assert!(error.message.contains("run"), "{}", error.message);

    let in_process = handle.dispatch(request);
    assert!(in_process.is_success(), "{in_process:?}");
    release.send(()).unwrap();
    busy.join().unwrap();
    drop(server);
    thread.stop().unwrap();
}

#[test]
fn the_socket_frames_real_editor_commands_and_malformed_lines() {
    crate::initialize_editor_registry();
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("editor.sock");
    let guard = acacia_editor_protocol::control::spawn(socket.clone(), |line, _stop| {
        let host = acacia_editor::host::EditorHost::new();
        let mut session = EditorSession::new();
        acacia_editor::protocol::dispatch_session_line(&host, &mut session, line).json
    })
    .unwrap();
    let mut stream = UnixStream::connect(&socket).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let mut call = |line: &str| {
        writeln!(stream, "{line}").unwrap();
        let mut reply = String::new();
        BufReader::new(&stream).read_line(&mut reply).unwrap();
        serde_json::from_str::<serde_json::Value>(reply.trim()).unwrap()
    };

    let snapshot = call(r#"{"api":"Acacia.Editor.Session.Snapshot","arguments":{}}"#);
    assert!(snapshot["error"].is_null(), "unexpected error: {snapshot}");
    assert!(!snapshot["value"].is_null(), "expected a headless snapshot");
    assert_eq!(call("not json")["error"]["kind"], "InvalidArguments");
    drop(guard);
}

#[test]
fn closing_a_headless_session_at_rest_wakes_wait_until_stopped_without_polling() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let path = temp.path().join("editor.sock");
    let thread =
        SessionThread::spawn_services(|| EditorServices::headless(EditorSession::new()).map_err(Into::into)).unwrap();
    let handle = thread.handle();
    handle.run_frames(Duration::from_millis(20), Waker::noop().clone());
    handle.with_session(|_| ()).unwrap();
    let server = handle.start_control(path.clone()).unwrap();

    std::thread::sleep(Duration::from_millis(80));
    let settled_version = handle.version();

    let (done_tx, done_rx) = mpsc::channel();
    let waiter = std::thread::spawn({
        let handle = handle.clone();
        move || {
            handle.wait_until_stopped(None);
            let _ = done_tx.send(());
        }
    });

    std::thread::sleep(Duration::from_millis(150));
    assert!(done_rx.try_recv().is_err(), "waiter exited before close");
    assert_eq!(
        handle.version(),
        settled_version,
        "waiting to stop must not poll or publish on the session thread"
    );

    let mut stream = UnixStream::connect(&path).unwrap();
    stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
    let closed = exchange(
        &mut stream,
        acacia_editor_protocol::agentic::request(
            api::AGENTIC_RUN,
            serde_json::json!({ "operation": api::EDITOR_SESSION_CLOSE }),
        )
        .unwrap(),
    );
    assert!(closed.is_success(), "{closed:?}");

    done_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("close over the socket must wake wait_until_stopped");
    drop(server);
    waiter.join().unwrap();
    thread.stop().unwrap();
}

#[test]
fn wait_until_stopped_honors_idle_timeout_without_polling_the_session_thread() {
    crate::initialize_editor_registry();
    let thread =
        SessionThread::spawn_services(|| EditorServices::headless(EditorSession::new()).map_err(Into::into)).unwrap();
    let handle = thread.handle();
    handle.run_frames(Duration::from_millis(20), Waker::noop().clone());
    handle.with_session(|_| ()).unwrap();
    std::thread::sleep(Duration::from_millis(60));
    let settled_version = handle.version();

    let started = std::time::Instant::now();
    handle.wait_until_stopped(Some(Duration::from_millis(80)));
    assert!(started.elapsed() < Duration::from_secs(2));
    assert_eq!(handle.version(), settled_version);
    thread.stop().unwrap();
}
