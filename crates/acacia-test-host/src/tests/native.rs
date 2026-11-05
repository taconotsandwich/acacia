use super::*;
use acacia_script_rs::ScriptCtx;
use acacia_test::{
    acacia_test,
    native::{ScriptTest, TestContext, TestStep},
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

#[acacia_test(max_frames = 8)]
#[derive(Default)]
struct ApplicationCase;
impl ScriptTest for ApplicationCase {
    fn resume(
        &mut self,
        _: &mut ScriptCtx<'_>,
        test: &mut TestContext,
    ) -> Result<TestStep, TestFailure> {
        test.observe("completed", true)?;
        Ok(TestStep::Complete)
    }
}

fn run(fail: bool) -> (TestResult, usize) {
    let directory = tempfile::tempdir().unwrap();
    let descriptor = native::discover()
        .unwrap()
        .into_iter()
        .find(|test| test.name == "ApplicationCase")
        .unwrap();
    let evidence = Evidence::new(
        directory.path().join("artifacts"),
        directory.path(),
        &descriptor.id,
        false,
    )
    .unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let captured = calls.clone();
    let mut app = App::new();
    app.add_plugins(acacia_app::DefaultPlugins);
    app.add_shutdown_hook("application", move |_| {
        captured.fetch_add(1, Ordering::Relaxed);
        Ok(())
    });
    if fail {
        app.add_system(acacia_ecs::Phase::Update, || panic!("application failed"));
    }
    let result = pollster::block_on(run_native(
        app,
        &descriptor.id,
        Default::default(),
        evidence,
    ))
    .unwrap();
    (result, calls.load(Ordering::Relaxed))
}

#[test]
fn constructed_app_case_uses_session_evidence_and_scoped_shutdown() {
    let (result, calls) = run(false);
    assert_eq!(result.status, TestStatus::Passed, "{:?}", result.failures);
    assert_eq!(calls, 1);
    assert_eq!(result.observations.len(), 1);
    assert!(native::snapshot().is_none());
}

#[test]
fn application_failure_shuts_down_and_clears_the_case_before_retry() {
    let (result, calls) = run(true);
    assert_eq!(result.status, TestStatus::Failed);
    assert!(
        result
            .failures
            .iter()
            .any(|failure| failure.message.contains("application failed"))
    );
    assert_eq!(calls, 1);
    assert!(native::snapshot().is_none());
    assert_eq!(run(false).0.status, TestStatus::Passed);
}

#[test]
fn unknown_case_still_shuts_down_and_reports_cleanup_failure() {
    let directory = tempfile::tempdir().unwrap();
    let evidence = Evidence::new(
        directory.path().join("artifacts"),
        directory.path(),
        "unknown",
        false,
    )
    .unwrap();
    let mut app = App::new();
    app.add_shutdown_hook("application", |_| Err("cleanup failed".into()));
    let error =
        pollster::block_on(run_native(app, "unknown", Default::default(), evidence)).unwrap_err();
    assert!(error.message.contains("unknown application test"));
    assert!(error.message.contains("cleanup failed"));
}
