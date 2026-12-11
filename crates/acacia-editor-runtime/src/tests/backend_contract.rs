use super::*;

use acacia_editor_play::backend_contract;

/// The live in-process backend answers the same `PlayModeBackend` contract any
/// other implementation does.
///
/// The suite lives in `acacia-editor-play` and touches a backend only through
/// the trait, so a backend that forwards these calls to another process can be
/// held to this exact set of clauses and the two compared clause for clause.
/// The world it enters carries no components and no scripts, so this stays a
/// windowless, GPU-free, unbuilt-project run.
#[test]
fn backend_contract_holds_for_the_in_process_runtime_backend() {
    let project = tempfile::tempdir().expect("temp project root");
    crate::test_support::publish_empty_editor_imports(project.path());

    backend_contract::run_all(project.path(), || RuntimePlayBackend::new(&[]));
}
