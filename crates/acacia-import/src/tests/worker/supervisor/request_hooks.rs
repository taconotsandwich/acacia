use super::*;
use acacia_import_core::worker_request_hooks::{WorkerRequestCleanupError, WorkerRequestHook, WorkerRequestHooks};

fn short_timeout(_request: &ImportExecuteRequest) -> Option<Duration> {
    Some(Duration::from_millis(100))
}

fn cleanup_request(request: &ImportExecuteRequest) -> Result<(), WorkerRequestCleanupError> {
    std::fs::remove_file(std::path::Path::new(request.source_path()).with_extension("partial")).map_err(|source| {
        WorkerRequestCleanupError::IO {
            action: "remove fixture partial output",
            source,
        }
    })
}

fn hooked_supervisor() -> WorkerSupervisor {
    let initialization = WorkerInitialization::new(
        ENGINE_IDENTITY,
        ImportTarget::default(),
        vec!["acacia-core".to_string(), PACKAGE_ID.to_string()],
        Vec::new(),
    )
    .unwrap();
    let mut hooks = WorkerRequestHooks::default();
    hooks.register(WorkerRequestHook::new(IMPORTER_ID, short_timeout, cleanup_request));
    WorkerSupervisor::start(
        &fixture_worker_path(),
        &initialization,
        pool_config(1, Duration::from_secs(5), Duration::from_secs(30)),
        hooks,
        crate::ImportPreparationControl::default(),
    )
    .expect("start supervisor fixture worker")
    .0
}

#[test]
fn request_hook_timeout_retires_a_blocked_importer_and_cleans_partial_outputs() {
    let project = tempfile::tempdir().unwrap();
    let request = probe_request(project.path(), "blocked.supervisor", "block");
    let partial = request.source.with_extension("partial");
    std::fs::write(&partial, b"partial artifact").unwrap();
    let supervisor = hooked_supervisor();

    let failure = supervisor
        .invoke(IMPORTER_ID, ImporterRequest::Execute(request.request.clone()), &mut ())
        .expect_err("hook timeout must stop the blocked importer");

    assert_execution_failure(&failure, ImportFailureKind::TimedOut, &request.request);
    assert!(!partial.exists(), "request hook must remove partial outputs");
}
