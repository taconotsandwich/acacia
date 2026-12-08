use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use acacia_ecs::Resource;

use super::*;

struct DropProbe(Arc<AtomicUsize>);

impl Resource for DropProbe {}

impl Drop for DropProbe {
    fn drop(&mut self) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

fn cleanup_fails(_world: &mut acacia_ecs::World) -> Result<(), String> {
    Err("cleanup failed".to_string())
}

fn cleanup_succeeds(_world: &mut acacia_ecs::World) -> Result<(), String> {
    Ok(())
}

fn cleanup_must_not_run(_world: &mut acacia_ecs::World) -> Result<(), String> {
    panic!("completed managed generation cleanup ran twice")
}

fn app_with_shutdown_counter(counter: Arc<AtomicUsize>) -> App {
    let mut app = App::new();
    app.add_shutdown_hook("editor-session-test-counter", move |_| {
        counter.fetch_add(1, Ordering::SeqCst);
        Ok(())
    });
    app
}

#[test]
fn finish_and_drop_shutdown_app_exactly_once() {
    let shutdowns = Arc::new(AtomicUsize::new(0));
    let mut app = OwnedApp::new(app_with_shutdown_counter(shutdowns.clone()));

    app.finish().expect("first finish should succeed");
    app.finish().expect("repeated finish should be a no-op");
    drop(app);

    assert_eq!(shutdowns.load(Ordering::SeqCst), 1);
}

#[test]
fn failed_managed_cleanup_defers_shutdown_until_successful_retry() {
    let shutdowns = Arc::new(AtomicUsize::new(0));
    let mut app = OwnedApp::new(app_with_shutdown_counter(shutdowns.clone()));
    app.set_managed_cleanup_for_tests(cleanup_fails);

    assert_eq!(
        app.finish().unwrap_err(),
        OwnedAppFinishError::ManagedCleanup("cleanup failed".to_string())
    );
    assert!(app.managed_cleanup_pending());
    assert_eq!(shutdowns.load(Ordering::SeqCst), 0);

    app.set_managed_cleanup_for_tests(cleanup_succeeds);
    app.finish().expect("cleanup retry should succeed");
    app.finish().expect("finished app should remain idempotent");
    drop(app);

    assert_eq!(shutdowns.load(Ordering::SeqCst), 1);
}

#[test]
fn completed_managed_generation_is_not_cleaned_twice() {
    let shutdowns = Arc::new(AtomicUsize::new(0));
    let mut app = OwnedApp::new(app_with_shutdown_counter(shutdowns.clone()));
    app.managed_runtime_owned = true;
    app.managed_cleanup = cleanup_must_not_run;

    app.finish()
        .expect("a completed managed generation only needs App shutdown");
    drop(app);

    assert_eq!(shutdowns.load(Ordering::SeqCst), 1);
}

#[test]
fn shutdown_failure_is_terminal_cached_and_drops_the_app() {
    let hook_calls = Arc::new(AtomicUsize::new(0));
    let resource_drops = Arc::new(AtomicUsize::new(0));
    let mut app = App::new();
    app.add_resource(DropProbe(resource_drops.clone()));
    let observed_hook_calls = hook_calls.clone();
    app.add_shutdown_hook("terminal-failure", move |_| {
        observed_hook_calls.fetch_add(1, Ordering::SeqCst);
        Err("shutdown rejected".to_string())
    });
    let mut app = OwnedApp::new(app);

    let first = app.finish().expect_err("shutdown must fail");

    assert!(matches!(
        &first,
        OwnedAppFinishError::Shutdown(error) if error.to_string().contains("shutdown rejected")
    ));
    assert_eq!(app.finish(), Err(first));
    assert!(app.app.is_none());
    assert_eq!(hook_calls.load(Ordering::SeqCst), 1);
    assert_eq!(resource_drops.load(Ordering::SeqCst), 1);

    drop(app);
    assert_eq!(hook_calls.load(Ordering::SeqCst), 1);
    assert_eq!(resource_drops.load(Ordering::SeqCst), 1);
}

#[test]
fn dropping_unfinished_owned_app_runs_shutdown() {
    let shutdowns = Arc::new(AtomicUsize::new(0));
    let app = OwnedApp::new(app_with_shutdown_counter(shutdowns.clone()));
    drop(app);

    assert_eq!(shutdowns.load(Ordering::SeqCst), 1);
}
