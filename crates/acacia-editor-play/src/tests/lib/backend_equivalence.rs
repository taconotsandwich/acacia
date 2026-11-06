//! Do the two backends the editor can install answer the play contract the same
//! way?
//!
//! An out-of-process backend may replace an in-process one only if nothing a
//! host can observe changes when the live world moves behind a pipe. These cases
//! drive the whole backend-agnostic suite twice -- once against a backend that
//! owns its session in this process, once against an [`IpcPlayBackend`] driving
//! the compiled play child named by `ACACIA_PLAY_CHILD_PATH` -- record what
//! every call answered, and compare the two records step for step.
//!
//! The in-process side is this crate's own session-owning backend rather than
//! the engine's `RuntimePlayBackend`. That one lives in `acacia-editor-runtime`,
//! which depends on this crate, so naming it here would close a dependency
//! cycle; it is held to this very suite from there, by
//! `backend_contract_holds_for_the_in_process_runtime_backend`, and it is the
//! backend the child at the far end of this wire owns. The two cases together
//! therefore say that the backend the editor installs today and the one it would
//! install after the switch answer one contract identically.
//!
//! Nothing here is skipped when the child is missing: a play child that was not
//! built is a run that proved nothing, so it fails and says how to build one.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::backend_contract::{self, Transcript};
use crate::ipc_backend::{CHILD_PATH_VAR, IpcPlayBackend};
use crate::{PlayModeBackend, PlayRunMode};

use super::backend_contract_suite::StatefulFakeBackend;

/// The whole suite, answered in this process and answered across a process
/// boundary, is answered the same way.
#[test]
fn the_in_process_and_ipc_backends_answer_the_contract_identically() {
    let project = scratch_project("transcripts");

    let in_process = backend_contract::record_all(&project, StatefulFakeBackend::default);
    let over_ipc = backend_contract::record_all(&project, spawn_child);

    assert_transcripts_agree(&in_process, &over_ipc);
    std::fs::remove_dir_all(&project).ok();
}

/// A child that answered the lifecycle is still a child that leaves when it is
/// told to: the last observable of an out-of-process session is how the process
/// behind it ended.
#[test]
fn the_play_child_exits_cleanly_after_the_contract_lifecycle() {
    let project = scratch_project("shutdown");
    let mut backend = spawn_child();

    backend_contract::exit_returns_to_the_inactive_contract(&project, &mut backend);
    backend_contract::enter_after_exit_starts_a_fresh_session(&project, &mut backend);

    let status = backend
        .shutdown()
        .expect("play child cleanup must succeed")
        .expect("shutting the backend down must reap the play child");
    assert!(
        status.success(),
        "the play child must leave its service loop cleanly, got {status}"
    );
    std::fs::remove_dir_all(&project).ok();
}

/// While Play runs, the child ticks the game on its own loop: frames advance
/// with no step from the host, a step waits until the host pauses, and the
/// child still leaves cleanly when it is told to.
#[test]
fn the_play_child_runs_the_game_on_its_own_loop() {
    let project = scratch_project("own-loop");
    let mut backend = spawn_child();
    backend
        .enter(&backend_contract::minimal_world(), &project)
        .expect("the contract world must enter");

    backend
        .set_run_mode(PlayRunMode::Running)
        .expect("the child has a loop of its own");
    let deadline = Instant::now() + Duration::from_secs(10);
    let mut frame = 0;
    while frame < 3 {
        assert!(
            Instant::now() < deadline,
            "the child's loop stalled at frame {frame}"
        );
        std::thread::sleep(Duration::from_millis(5));
        frame = backend
            .poll(None)
            .expect("a running child answers polls")
            .frame;
    }
    assert!(
        backend.step(1).is_err(),
        "a step while the child's loop runs must be refused"
    );

    backend.set_run_mode(PlayRunMode::Paused).unwrap();
    let paused_at = backend.poll(None).unwrap().frame;
    let stepped = backend.step(2).expect("a paused child steps");
    assert_eq!(stepped.frame, paused_at + 2);

    let status = backend
        .shutdown()
        .expect("play child cleanup must succeed")
        .expect("shutting the backend down must reap the play child");
    assert!(status.success(), "got {status}");
    std::fs::remove_dir_all(&project).ok();
}

/// Play keeps the built player's save data, protected as the player protects
/// it, and the player reads that protection's key from its environment. The
/// child is started with the editor's environment, so a key the editor sees
/// opens Play's saves as well.
#[test]
fn the_play_child_protects_saves_with_the_key_the_editor_sees() {
    let project = scratch_project("protected-saves");
    let key_env = format!("ACACIA_TEST_PLAY_CHILD_SAVE_KEY_{}", std::process::id());
    // FIXME: Audit that the environment access only happens in single-threaded code.
    unsafe { std::env::set_var(&key_env, "play-child-secret") };
    std::fs::write(
        project.join("acacia.toml"),
        "[engine.packages]\nenabled = [\"acacia-persistence\"]\n",
    )
    .unwrap();
    std::fs::create_dir_all(project.join("settings/player")).unwrap();
    std::fs::write(
        project.join("settings/player/persistence.acaciadata"),
        format!(
            "encryption = \"aes-256-gcm\"\nintegrity = \"hmac-sha256\"\nsecret_key_env = \"{key_env}\"\n"
        ),
    )
    .unwrap();
    let mut backend = spawn_child();

    let entered = backend.enter(&backend_contract::minimal_world(), &project);
    // FIXME: Audit that the environment access only happens in single-threaded code.
    unsafe { std::env::remove_var(&key_env) };
    entered.expect("the child must open save data protected as the player's");

    let status = backend
        .shutdown()
        .expect("play child cleanup must succeed")
        .expect("shutting the backend down must reap the play child");
    assert!(status.success(), "got {status}");
    std::fs::remove_dir_all(&project).ok();
}

/// Fail with the first step the two runs disagree on, or with the fact that
/// there were no steps at all: two empty transcripts are equal, and equality
/// that observed nothing is not agreement.
fn assert_transcripts_agree(in_process: &Transcript, over_ipc: &Transcript) {
    assert!(
        !in_process.steps.is_empty(),
        "the contract suite must record what it drove"
    );
    if let Some(difference) =
        backend_contract::difference(("in-process", in_process), ("over IPC", over_ipc))
    {
        panic!("{difference}");
    }
}

/// The out-of-process backend, driving the compiled play child.
fn spawn_child() -> IpcPlayBackend {
    IpcPlayBackend::from_env().unwrap_or_else(|error| {
        panic!(
            "the compiled play child must spawn, got {error}\n\
             Build it and name it:\n\
             cargo build -p acacia-play-child\n\
             export {CHILD_PATH_VAR}=$CARGO_TARGET_DIR/debug/acacia-play-child"
        )
    })
}

/// An existing, empty directory to enter play from.
///
/// The contract world reads nothing out of its project root, but a backend still
/// resolves one, and both runs are given the same one so that neither side can
/// differ over where it was pointed.
fn scratch_project(case: &str) -> PathBuf {
    let project = std::env::temp_dir().join(format!(
        "acacia-play-equivalence-{}-{case}",
        std::process::id()
    ));
    std::fs::create_dir_all(&project).expect("a scratch project root must be creatable");
    project
}
