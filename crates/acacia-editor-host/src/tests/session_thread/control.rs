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
    let thread = SessionThread::spawn(EditorSession::new).unwrap();
    let handle = thread.handle();
    let server = handle.start_control(path.clone()).unwrap();
    let mut stream = UnixStream::connect(&path).unwrap();
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();
    let before = handle.version();
    let response = exchange(
        &mut stream,
        EditorHostRequest::new(api::SCRIPTING_LOCK_SCRIPT_RELOAD),
    );
    assert!(response.is_success(), "{response:?}");
    assert!(handle.version() > before);
    let request = EditorHostRequest::new(api::SCRIPTING_SCRIPT_RELOAD_STATE);
    assert_eq!(
        exchange(&mut stream, request.clone()),
        handle.dispatch(request)
    );
    drop(server);
    assert!(!path.exists());
    thread.stop().unwrap();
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
    let line = encode_request(&EditorHostRequest::new(api::SCRIPTING_LOCK_SCRIPT_RELOAD)).unwrap();
    let response = crate::control::dispatch::dispatch_request(
        &line,
        &std::sync::atomic::AtomicBool::new(false),
        Duration::from_millis(10),
        |request| handle.post_control(request),
    );
    assert!(response.contains("queued request cancelled"));
    release.send(()).unwrap();
    slow.join().unwrap();
    handle.with_session(|_| ()).unwrap();
    let response = handle.dispatch(EditorHostRequest::new(api::SCRIPTING_SCRIPT_RELOAD_STATE));
    let acacia_editor_protocol::EditorHostValue::Object(fields) = response
        .value
        .unwrap_or(acacia_editor_protocol::EditorHostValue::Null)
    else {
        unreachable!()
    };
    assert_eq!(fields["locked"].as_bool(), Some(false));
    thread.stop().unwrap();
}

#[test]
fn a_query_over_the_socket_answers_while_the_session_thread_is_busy() {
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
    stream
        .set_read_timeout(Some(Duration::from_secs(5)))
        .unwrap();

    let request = EditorHostRequest::new(api::SCRIPTING_SCRIPT_RELOAD_STATE);
    let answered = exchange(&mut stream, request.clone());

    assert!(answered.is_success(), "{answered:?}");
    assert_eq!(answered, handle.dispatch(request));
    release.send(()).unwrap();
    busy.join().unwrap();
    drop(server);
    thread.stop().unwrap();
}
