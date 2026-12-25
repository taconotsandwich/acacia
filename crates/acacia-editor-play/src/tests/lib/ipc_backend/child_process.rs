//! The failure cases that need a real process behind the proxy: tiny shell
//! children that exit, garble or hang, and one smoke case against the compiled
//! play child.

use crate::ipc_backend::{CHILD_PATH_VAR, configured_child};

use super::*;

#[test]
fn a_child_that_exits_before_answering_fails_the_call_with_its_status() {
    let mut child = child_command("#!/bin/sh\nexit 3\n");
    let mut backend =
        IpcPlayBackend::spawn_command(&mut child, REQUEST_TIMEOUT).expect("a child that exits at once still starts");
    assert!(backend.child_id().is_some_and(|id| id != 0));

    let error = backend
        .set_viewport(sized(320, 240))
        .expect_err("a call to a dead child must fail rather than block");
    let message = error.to_string();
    assert!(
        message.contains("the process exited with status 3"),
        "the failure must carry the child's exit status, got {message}"
    );
    assert_eq!(
        backend.step(1).expect_err("a dead child must stay dead").to_string(),
        message,
        "later calls must repeat the failure without touching the pipes"
    );
    assert!(!backend.is_active());

    assert!(
        backend.shutdown().expect("child cleanup must succeed").is_some(),
        "the child must have been reaped"
    );
}

#[test]
fn a_child_keeps_its_pipelines_where_its_host_does() {
    let mut host = Command::new("host");
    acacia_paths::pipeline_cache::share_directory(&mut host);
    let mut child = child_command("read request");
    let backend = IpcPlayBackend::spawn_command(&mut child, REQUEST_TIMEOUT).expect("a stand-in child must spawn");
    backend.shutdown().expect("child cleanup must succeed");

    let environment: Vec<_> = child.get_envs().collect();
    for variable in host.get_envs() {
        assert!(
            environment.contains(&variable),
            "{variable:?} is not in {environment:?}"
        );
    }
}

#[test]
fn the_last_lines_of_a_child_that_died_are_there_when_the_call_reports_it() {
    let mut child = child_command("read request; echo 'thread panicked' >&2; echo 'at game.rs' >&2; exit 101");
    let mut backend = IpcPlayBackend::spawn_command(&mut child, REQUEST_TIMEOUT).expect("a stand-in child must spawn");
    let world = minimal_world();

    backend
        .enter(PlaySessionStart::new(&world, Path::new("/projects/demo")))
        .expect_err("a child that dies must fail the enter");

    let lines: Vec<_> = backend.take_stderr_logs().into_iter().map(|log| log.message).collect();
    assert_eq!(lines, ["thread panicked", "at game.rs"]);
    assert!(
        backend.take_stderr_logs().is_empty(),
        "each line must be answered with once"
    );
}

/// The child writes three script logs and answers each of a step and a poll
/// with one of them, so the last is the one its end takes with it.
#[test]
fn a_script_log_an_answer_brought_is_not_among_the_lines_of_stderr() {
    let event = |message: &str| {
        format!(
            "echo '2026-01-02T03:04:05Z  WARN acacia_scripting_ffi::ffi::debug::log: \
             [General] {message} category=\"General\"' >&2"
        )
    };
    let answer = |id, response| ipc::encode(&ResponseEnvelope::to(id, response)).expect("an answer must encode");
    let stepped = answer(
        1,
        Response::Step(Ok(PlayStepResult {
            logs: vec![PlayLog::new(PlayLogLevel::Warn, "stepped", "csharp:Game.cs:7")],
            ..PlayStepResult::default()
        })),
    );
    let polled = answer(
        2,
        Response::Progress(Ok(PlayProgress {
            logs: vec![PlayLog::new(PlayLogLevel::Warn, "polled", "csharp:Game.cs:8")],
            ..PlayProgress::default()
        })),
    );
    let script = format!(
        "read request; {}; printf '%s' '{stepped}'; read request; {}; printf '%s' '{polled}'; \
         read request; {}; echo done >&2",
        event("stepped"),
        event("polled"),
        event("unsent"),
    );
    let mut backend =
        IpcPlayBackend::spawn_command(&mut child_command(&script), REQUEST_TIMEOUT).expect("a stand-in must spawn");

    assert_eq!(backend.step(1).expect("a scripted step").logs[0].message, "stepped");
    assert_eq!(backend.poll(None).expect("a scripted poll").logs[0].message, "polled");
    let last: Vec<_> = backend.retire().into_iter().map(|log| log.message).collect();

    assert_eq!(last.len(), 2, "{last:?}");
    assert!(last[0].contains("[General] unsent"), "{last:?}");
    assert_eq!(last[1], "done");
}

#[test]
fn a_child_that_answers_with_garbage_fails_the_call_with_a_decode_error() {
    // The child reads the request first, so the answer -- not a broken pipe --
    // is what fails the call.
    let mut child = child_command("#!/bin/sh\nread request\nprintf garbage\nexit 7\n");
    // `snapshot` observes through `&self`, so the proxy needs no mutable
    // binding here.
    let backend = IpcPlayBackend::spawn_command(&mut child, REQUEST_TIMEOUT).expect("a stand-in child must spawn");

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
        backend.shutdown().expect("child cleanup must succeed").is_some(),
        "the child must have been reaped"
    );
}

#[test]
fn a_child_that_answers_with_a_complete_garbage_line_is_killed_without_waiting_exit_grace() {
    let mut child = child_command("#!/bin/sh\nread request\nprintf 'garbage\\n'\nexec sleep 30\n");
    let backend = IpcPlayBackend::spawn_command(&mut child, REQUEST_TIMEOUT).expect("a stand-in child must spawn");

    let started = Instant::now();
    let error = backend
        .snapshot()
        .expect_err("a complete malformed line must fail the call");
    assert!(
        started.elapsed() < Duration::from_millis(1500),
        "retire must not wait out EXIT_GRACE when the decode failure came from a complete line"
    );
    let message = error.to_string();
    assert!(
        message.contains("not a response frame"),
        "the failure must report the decode error, got {message}"
    );
    assert!(
        message.contains("killed by a signal"),
        "the failure must report immediate termination, got {message}"
    );
    assert!(!message.contains("cleanup failed"), "{message}");

    let status = backend
        .shutdown()
        .expect("child cleanup must succeed")
        .expect("the child must have been reaped");
    assert!(
        status.code().is_none(),
        "the child must have been killed by a signal, got {status}"
    );
}

/// A child that takes a request and then says nothing must not hold the caller.
///
/// The deadline is what ends the call, and ending it is not enough on its own:
/// the child is killed and reaped there and then, so nothing is left running
/// behind a proxy that will never read its pipe again.
#[test]
fn a_child_that_never_answers_is_killed_by_the_deadline() {
    crate::ipc_backend::workloads::check(crate::ipc_backend::workloads::Case::SnapshotDeadline);
}

#[test]
fn the_child_path_variable_must_name_an_absolute_path() {
    let unset = configured_child(None).expect_err("an unset variable must be refused");
    assert!(
        unset.to_string().contains(CHILD_PATH_VAR),
        "the refusal must name the variable, got {unset}"
    );

    let relative =
        configured_child(Some("target/debug/acacia-play-child".into())).expect_err("a relative path must be refused");
    let message = relative.to_string();
    assert!(
        message.contains(CHILD_PATH_VAR) && message.contains("absolute"),
        "the refusal must say what is wrong, got {message}"
    );

    let absolute =
        configured_child(Some("/workspace/acacia-play-child".into())).expect("an absolute path must be accepted");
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
        assert!(!backend.is_active(), "a freshly spawned child must report no session");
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
