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

use crate::backend_contract::{self, Transcript};
use crate::ipc_backend::{IpcPlayBackend, CHILD_PATH_VAR};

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
