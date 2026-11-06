//! The failure cases that need a real process behind the proxy: tiny shell
//! children that exit, garble or hang, and one smoke case against the compiled
//! play child.

use crate::ipc_backend::{CHILD_PATH_VAR, configured_child};

use super::*;

#[test]
fn a_child_that_exits_before_answering_fails_the_call_with_its_status() {
    let mut child = child_command("#!/bin/sh\nexit 3\n");
    let mut backend = IpcPlayBackend::spawn_command(&mut child, REQUEST_TIMEOUT)
        .expect("a child that exits at once still starts");

    let error = backend
        .set_viewport(sized(320, 240))
        .expect_err("a call to a dead child must fail rather than block");
    let message = error.to_string();
    assert!(
        message.contains("the process exited with status 3"),
        "the failure must carry the child's exit status, got {message}"
    );
    assert_eq!(
        backend
            .step(1)
            .expect_err("a dead child must stay dead")
            .to_string(),
        message,
        "later calls must repeat the failure without touching the pipes"
    );
    assert!(!backend.is_active());

    assert!(
        backend
            .shutdown()
            .expect("child cleanup must succeed")
            .is_some(),
        "the child must have been reaped"
    );
}

#[test]
fn a_child_that_answers_with_garbage_fails_the_call_with_a_decode_error() {
    // The child reads the request first, so the answer -- not a broken pipe --
    // is what fails the call.
    let mut child = child_command("#!/bin/sh\nread request\nprintf garbage\nexit 7\n");
    // `snapshot` observes through `&self`, so the proxy needs no mutable
    // binding here.
    let backend = IpcPlayBackend::spawn_command(&mut child, REQUEST_TIMEOUT)
        .expect("a stand-in child must spawn");

    let error = backend
        .snapshot()
        .expect_err("an answer that is not a frame must fail the call");
    let message = error.to_string();
    assert!(
        message.contains("not a response frame"),
        "the failure must report the decode error, got {message}"
    );
    assert!(
        message.contains("the process exited with status 7"),
        "the failure must also carry the child's exit status, got {message}"
    );

    assert!(
        backend
            .shutdown()
            .expect("child cleanup must succeed")
            .is_some(),
        "the child must have been reaped"
    );
}

/// A child that takes a request and then says nothing must not hold the caller.
///
/// The deadline is what ends the call, and ending it is not enough on its own:
/// the child is killed and reaped there and then, so nothing is left running
/// behind a proxy that will never read its pipe again.
#[test]
fn a_child_that_never_answers_is_killed_by_the_deadline() {
    let mut child = child_command("#!/bin/sh\nread request\nexec sleep 30\n");
    // `snapshot` observes through `&self`, so both calls below need no mutable
    // binding.
    let backend = IpcPlayBackend::spawn_command(&mut child, Duration::from_millis(200))
        .expect("a stand-in child must spawn");

    let started = Instant::now();
    let error = backend
        .snapshot()
        .expect_err("an answer that never comes must fail the call");
    let waited = started.elapsed();
    assert!(
        waited < Duration::from_secs(2),
        "the call must end on its own deadline, waited {waited:?}"
    );
    let message = error.to_string();
    assert!(
        message.contains("did not answer within 200 ms"),
        "the failure must name the deadline, got {message}"
    );
    assert!(
        message.contains("killed by a signal"),
        "the failure must say the hung child was killed, got {message}"
    );
    assert_eq!(
        backend
            .snapshot()
            .expect_err("a retired channel must refuse")
            .to_string(),
        message,
        "later calls must repeat the failure without touching the pipes"
    );

    let status = backend
        .shutdown()
        .expect("child cleanup must succeed")
        .expect("the hung child must already have been reaped");
    assert!(
        status.code().is_none(),
        "the hung child must have been killed rather than left to exit, got {status}"
    );
}

#[test]
fn the_child_path_variable_must_name_an_absolute_path() {
    let unset = configured_child(None).expect_err("an unset variable must be refused");
    assert!(
        unset.to_string().contains(CHILD_PATH_VAR),
        "the refusal must name the variable, got {unset}"
    );

    let relative = configured_child(Some("target/debug/acacia-play-child".into()))
        .expect_err("a relative path must be refused");
    let message = relative.to_string();
    assert!(
        message.contains(CHILD_PATH_VAR) && message.contains("absolute"),
        "the refusal must say what is wrong, got {message}"
    );

    let absolute = configured_child(Some("/workspace/acacia-play-child".into()))
        .expect("an absolute path must be accepted");
    assert_eq!(absolute, Path::new("/workspace/acacia-play-child"));
}

#[test]
fn the_compiled_play_child_moves_threads_answers_over_the_wire_and_is_reaped() {
    assert!(
        std::env::var_os(CHILD_PATH_VAR).is_some(),
        "{CHILD_PATH_VAR} is unset. Build the child and name it:\n\
         cargo build -p acacia-play-child\n\
         export {CHILD_PATH_VAR}=$CARGO_TARGET_DIR/debug/acacia-play-child"
    );
    let mut backend = IpcPlayBackend::from_env().expect("the compiled play child must spawn");
    let status = std::thread::spawn(move || {
        assert!(
            !backend.is_active(),
            "a freshly spawned child must report no session"
        );
        backend
            .set_viewport(sized(320, 240))
            .expect("the child must accept a viewport before entering play");
        assert!(
            !backend.scripts_loaded(),
            "a child with no session must report no scripts"
        );
        backend
            .shutdown()
            .expect("child cleanup must succeed")
            .expect("dropping the backend must reap the child")
    })
    .join()
    .expect("the IPC backend must move to another owner thread");
    assert!(
        status.success(),
        "the child must leave its loop cleanly on a shutdown request, got {status}"
    );
}
