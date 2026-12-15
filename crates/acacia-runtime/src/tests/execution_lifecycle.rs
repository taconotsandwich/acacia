use super::*;

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn startup_failure_preflight_shuts_down_once_and_returns_the_failure() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    let shutdowns = Arc::new(AtomicUsize::new(0));
    let observed_shutdowns = Arc::clone(&shutdowns);
    let mut app = App::new();
    app.add_shutdown_hook("test-count", move |_| {
        observed_shutdowns.fetch_add(1, Ordering::SeqCst);
        Ok(())
    });
    app.world.insert_resource(StartupError::new("managed bootstrap failed"));

    let failure = match prepare_app_for_execution(app) {
        Ok(_) => panic!("startup failure unexpectedly entered execution"),
        Err(AppPreparationError::Startup(failure)) => failure,
        Err(other) => panic!("expected startup failure, got {other}"),
    };

    assert_eq!(failure.summary(), "managed bootstrap failed");
    assert_eq!(shutdowns.load(Ordering::SeqCst), 1);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn startup_failure_preflight_combines_shutdown_failure() {
    let mut app = App::new();
    app.add_shutdown_hook("test-failure", |_| Err("shutdown rejected".into()));
    app.world.insert_resource(StartupError::new("managed bootstrap failed"));

    let error = match prepare_app_for_execution(app) {
        Ok(_) => panic!("startup failure unexpectedly entered execution"),
        Err(error) => error,
    };

    match error {
        AppPreparationError::StartupAndShutdown { startup, shutdown } => {
            assert_eq!(startup.summary(), "managed bootstrap failed");
            assert!(matches!(
                shutdown.failures(),
                [hook]
                    if hook.name() == "test-failure"
                        && hook.kind() == acacia_app::ShutdownHookFailureKind::Error
                        && hook.message() == "shutdown rejected"
            ));
        }
        other => panic!("expected combined startup/shutdown failure, got {other}"),
    }
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn successful_preflight_transfers_shutdown_ownership_without_running_it() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    let shutdowns = Arc::new(AtomicUsize::new(0));
    let observed_shutdowns = Arc::clone(&shutdowns);
    let mut app = App::new();
    app.add_shutdown_hook("test-count", move |_| {
        observed_shutdowns.fetch_add(1, Ordering::SeqCst);
        Ok(())
    });

    let mut app = match prepare_app_for_execution(app) {
        Ok(app) => app,
        Err(failure) => panic!("clean app rejected: {failure}"),
    };
    assert_eq!(shutdowns.load(Ordering::SeqCst), 0);
    app.shutdown().expect("clean app shutdown");
    assert_eq!(shutdowns.load(Ordering::SeqCst), 1);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn headless_execution_unwind_runs_shutdown_once() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    let shutdowns = Arc::new(AtomicUsize::new(0));
    let observed_shutdowns = Arc::clone(&shutdowns);
    let mut app = App::new();
    app.add_shutdown_hook("test-count", move |_| {
        observed_shutdowns.fetch_add(1, Ordering::SeqCst);
        Ok(())
    });

    let unwind = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = with_headless_shutdown::<()>(app, |_| panic!("headless execution failed"));
    }));

    assert!(unwind.is_err());
    assert_eq!(shutdowns.load(Ordering::SeqCst), 1);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn headless_exit_code_is_returned_after_shutdown() {
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };

    let shutdowns = Arc::new(AtomicUsize::new(0));
    let observed_shutdowns = Arc::clone(&shutdowns);
    let mut app = App::new();
    let exit = AppExit::default();
    let requested_exit = exit.clone();
    app.add_resource(exit);
    app.add_exclusive_system(acacia_ecs::Phase::Update, move |_| {
        requested_exit.request_with_code(23);
    });
    app.add_shutdown_hook("test-count", move |_| {
        observed_shutdowns.fetch_add(1, Ordering::SeqCst);
        Ok(())
    });

    let exit_code = run_headless_app_once(app).expect("headless shutdown succeeds");

    assert_eq!(exit_code, 23);
    assert_eq!(shutdowns.load(Ordering::SeqCst), 1);
}

#[cfg(not(target_arch = "wasm32"))]
#[test]
fn headless_shutdown_failure_prevents_exit_code_success() {
    let mut app = App::new();
    let exit = AppExit::default();
    let requested_exit = exit.clone();
    app.add_resource(exit);
    app.add_exclusive_system(acacia_ecs::Phase::Update, move |_| {
        requested_exit.request_with_code(23);
    });
    app.add_shutdown_hook("test-failure", |_| Err("shutdown rejected".into()));

    let failure = run_headless_app_once(app).unwrap_err();

    assert!(matches!(
        failure.failures(),
        [hook]
            if hook.name() == "test-failure"
                && hook.kind() == acacia_app::ShutdownHookFailureKind::Error
                && hook.message() == "shutdown rejected"
    ));
}

#[test]
fn startup_failure_exposes_recorded_errors() {
    let failure = StartupError::new("startup failed");
    assert_eq!(failure.errors(), ["startup failed".to_string()]);
}
