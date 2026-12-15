use std::error::Error;
use std::fmt;

use super::*;
use acacia_core::AssetId;

#[derive(Debug)]
struct TestHookError(&'static str);

impl fmt::Display for TestHookError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(self.0)
    }
}

impl Error for TestHookError {}

fn request(source: &std::path::Path) -> ImporterRequest {
    ImporterRequest::Execute(acacia_import_test_support::requests::execute_request(
        AssetId::new(),
        source.to_string_lossy(),
        "cache",
        acacia_asset::ImporterSettings::empty(),
    ))
}

fn short_timeout(_: &acacia_asset::ImportExecuteRequest) -> Option<Duration> {
    Some(Duration::from_secs(2))
}

fn cleanup_failure(_: &acacia_asset::ImportExecuteRequest) -> Result<(), WorkerRequestCleanupError> {
    Err(WorkerRequestCleanupError::hook(TestHookError(
        "remove partial test import",
    )))
}

#[test]
fn registered_hooks_limit_execute_timeout_and_clean_up_only_their_importer() {
    let mut hooks = WorkerRequestHooks::default();
    hooks.register(WorkerRequestHook::new("test", short_timeout, cleanup_failure));
    let directory = tempfile::tempdir().unwrap();
    let source = directory.path().join("asset.test");
    std::fs::write(&source, b"test").unwrap();
    let request = request(&source);

    assert_eq!(
        hooks.timeout("test", &request, Duration::from_secs(5)),
        Duration::from_secs(2)
    );
    assert_eq!(
        hooks.timeout("other", &request, Duration::from_secs(5)),
        Duration::from_secs(5)
    );
    let error = hooks.cleanup("test", &request).unwrap_err();
    assert!(matches!(&error, WorkerRequestCleanupError::Hook(_)));
    assert_eq!(error.to_string(), "remove partial test import");
    assert!(
        error
            .source()
            .and_then(|source| source.downcast_ref::<TestHookError>())
            .is_some()
    );
    assert!(hooks.cleanup("other", &request).is_ok());
}
