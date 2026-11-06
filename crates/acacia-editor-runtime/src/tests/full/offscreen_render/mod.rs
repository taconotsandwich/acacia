use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use super::*;

fn app_with_shutdown_counter(counter: Arc<AtomicUsize>) -> App {
    let mut app = App::new();
    app.add_shutdown_hook("offscreen-test-counter", move |_| {
        counter.fetch_add(1, Ordering::SeqCst);
        Ok(())
    });
    app
}

fn app_with_shutdown_failure(counter: Arc<AtomicUsize>) -> App {
    let mut app = App::new();
    app.add_shutdown_hook("offscreen-test-failure", move |_| {
        counter.fetch_add(1, Ordering::SeqCst);
        Err("injected offscreen shutdown failure".to_string())
    });
    app
}

#[test]
fn offscreen_app_success_and_error_shutdown_exactly_once() {
    let success_shutdowns = Arc::new(AtomicUsize::new(0));
    let result = with_offscreen_app(app_with_shutdown_counter(success_shutdowns.clone()), |_| {
        Ok(42_u32)
    });
    assert_eq!(result.unwrap(), 42);
    assert_eq!(success_shutdowns.load(Ordering::SeqCst), 1);

    let error_shutdowns = Arc::new(AtomicUsize::new(0));
    let result =
        with_offscreen_app::<()>(app_with_shutdown_counter(error_shutdowns.clone()), |_| {
            Err(PlayError::backend("injected render failure"))
        });
    assert!(matches!(result, Err(PlayError::Backend(_))));
    assert_eq!(error_shutdowns.load(Ordering::SeqCst), 1);
}

#[test]
fn offscreen_app_reports_and_combines_shutdown_failures() {
    let shutdowns = Arc::new(AtomicUsize::new(0));
    let error = with_offscreen_app(app_with_shutdown_failure(shutdowns.clone()), |_| Ok(42_u32))
        .expect_err("shutdown failure must fail the operation");
    assert!(
        error
            .to_string()
            .contains("injected offscreen shutdown failure"),
        "got: {error}"
    );
    assert_eq!(shutdowns.load(Ordering::SeqCst), 1);

    let shutdowns = Arc::new(AtomicUsize::new(0));
    let error = with_offscreen_app::<()>(app_with_shutdown_failure(shutdowns.clone()), |_| {
        Err(PlayError::backend("injected render failure"))
    })
    .expect_err("operation and shutdown failures must be combined");
    let message = error.to_string();
    assert!(
        message.contains("injected render failure"),
        "got: {message}"
    );
    assert!(
        message.contains("injected offscreen shutdown failure"),
        "got: {message}"
    );
    assert_eq!(shutdowns.load(Ordering::SeqCst), 1);
}

mod render_errors;
