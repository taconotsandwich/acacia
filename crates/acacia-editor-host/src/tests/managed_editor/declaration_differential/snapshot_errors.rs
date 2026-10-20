use super::*;

#[test]
fn startup_snapshot_readers_preserve_the_managed_failure_code() {
    let _lock = MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    managed_editor_dir();
    shutdown_startup_session().unwrap();

    check_failure(crate::managed_editor::open_windows().unwrap_err());
    check_failure(crate::managed_editor::viewport_overlays().unwrap_err());
}

fn check_failure(error: crate::managed_editor::ManagedEditorInvokeError) {
    match error {
        crate::managed_editor::ManagedEditorInvokeError::BootstrapFailed { code, detail } => {
            assert_eq!(code, -2);
            assert!(detail.contains("No managed editor startup session is loaded"));
        }
        error => panic!("expected a managed bootstrap failure, got {error}"),
    }
}
