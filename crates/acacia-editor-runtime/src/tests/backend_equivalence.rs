use super::*;

use acacia_editor_play::backend_contract;
use acacia_editor_play::ipc_backend::{CHILD_PATH_VAR, IpcPlayBackend};

/// The live backend answers the play contract the same way whether it runs in
/// this process or behind a pipe.
///
/// This is the gate that permits switching the editor over. One engine backend
/// is driven twice through the one suite -- as `RuntimePlayBackend` here, and as
/// the play child at the far end of an [`IpcPlayBackend`] -- and the transcripts
/// of what every call answered must be equal. Nothing but the process boundary
/// differs between the two runs, down to the project root they enter from, so a
/// difference is the boundary changing what a host can observe, and the failure
/// names the first step where that happens.
///
/// The suite compares what the contract can see: frame counts, world identity,
/// flags, and the kind and text of a refusal. The logs a session words its own
/// way are left out, because a host reads those and does not act on them.
///
/// The case never skips. A play child that was not built is a run that proved
/// nothing, so it fails and says how to build one.
#[test]
fn the_in_process_and_ipc_backends_answer_the_contract_identically() {
    let project = tempfile::tempdir().expect("temp project root");
    crate::test_support::publish_empty_editor_imports(project.path());

    let in_process = backend_contract::record_all(project.path(), || RuntimePlayBackend::new(&[]));
    let over_ipc = backend_contract::record_all(project.path(), spawn_child);

    assert!(
        !in_process.steps.is_empty(),
        "the contract suite must record what it drove"
    );
    if let Some(difference) = backend_contract::difference(("in-process", &in_process), ("over IPC", &over_ipc)) {
        panic!("{difference}");
    }
}

/// This same backend, reached through the compiled play child.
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
