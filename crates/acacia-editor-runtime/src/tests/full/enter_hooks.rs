use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

use acacia_ecs::{system::param::ResMut, Phase, Resource};

use super::*;

struct InstalledCounter(u32);
impl Resource for InstalledCounter {}

fn update_counter(mut counter: ResMut<InstalledCounter>) {
    counter.0 += 1;
}

#[test]
fn installed_services_run_in_the_same_loaded_play_world() {
    let project = tempfile::tempdir().unwrap();
    let mut backend = RuntimePlayBackend::new();
    let installed = Arc::new(AtomicUsize::new(0));
    let observed = installed.clone();
    backend
        .enter_with(&falling_body_world(10.0), project.path(), move |app| {
            observed.fetch_add(1, Ordering::SeqCst);
            app.world.insert_resource(InstalledCounter(41));
            app.add_system(Phase::Update, update_counter);
            Ok(())
        })
        .unwrap();

    assert_eq!(installed.load(Ordering::SeqCst), 1);
    assert_eq!(body_y(&backend.snapshot().unwrap()), 10.0);
    backend.step(1).unwrap();
    assert!(body_y(&backend.snapshot().unwrap()) < 10.0);
    assert_eq!(
        backend
            .session
            .as_ref()
            .unwrap()
            .app
            .world
            .resource::<InstalledCounter>()
            .0,
        42
    );
    backend.exit().unwrap();
    assert!(!backend.is_active());
}

#[test]
fn rejected_installation_shuts_down_its_app_and_allows_fresh_entry() {
    let project = tempfile::tempdir().unwrap();
    let mut backend = RuntimePlayBackend::new();
    let shutdowns = Arc::new(AtomicUsize::new(0));
    let observed = shutdowns.clone();
    let error = backend
        .enter_with(&falling_body_world(10.0), project.path(), move |app| {
            app.add_shutdown_hook("installed service", move |_| {
                observed.fetch_add(1, Ordering::SeqCst);
                Ok(())
            });
            Err(PlayError::backend("installation rejected"))
        })
        .unwrap_err();

    assert!(error.to_string().contains("installation rejected"));
    assert_eq!(shutdowns.load(Ordering::SeqCst), 1);
    assert!(!backend.is_active());
    backend
        .enter(&falling_body_world(20.0), project.path())
        .unwrap();
    assert_eq!(body_y(&backend.snapshot().unwrap()), 20.0);
    backend.exit().unwrap();
    assert_eq!(shutdowns.load(Ordering::SeqCst), 1);
}

#[test]
fn installation_and_shutdown_failures_both_reach_the_caller() {
    let project = tempfile::tempdir().unwrap();
    let mut backend = RuntimePlayBackend::new();
    let shutdowns = Arc::new(AtomicUsize::new(0));
    let observed = shutdowns.clone();
    let error = backend
        .enter_with(&falling_body_world(10.0), project.path(), move |app| {
            app.add_shutdown_hook("installed service", move |_| {
                observed.fetch_add(1, Ordering::SeqCst);
                Err("installed service shutdown failed".into())
            });
            Err(PlayError::backend("installation rejected"))
        })
        .unwrap_err();

    assert!(error.to_string().contains("installation rejected"));
    assert!(error
        .to_string()
        .contains("installed service shutdown failed"));
    assert_eq!(shutdowns.load(Ordering::SeqCst), 1);
    assert!(!backend.is_active());
    backend.exit().unwrap();
    assert_eq!(shutdowns.load(Ordering::SeqCst), 1);
}

#[test]
fn an_active_session_rejects_installation_without_invoking_it() {
    let project = tempfile::tempdir().unwrap();
    let mut backend = RuntimePlayBackend::new();
    backend
        .enter(&falling_body_world(10.0), project.path())
        .unwrap();
    let mut invoked = false;
    let error = backend
        .enter_with(&falling_body_world(20.0), project.path(), |_| {
            invoked = true;
            Ok(())
        })
        .unwrap_err();
    assert!(matches!(error, PlayError::AlreadyActive));
    assert!(!invoked);
    assert_eq!(body_y(&backend.snapshot().unwrap()), 10.0);
    backend.step(1).unwrap();
    assert!(body_y(&backend.snapshot().unwrap()) < 10.0);
    backend.exit().unwrap();
}
