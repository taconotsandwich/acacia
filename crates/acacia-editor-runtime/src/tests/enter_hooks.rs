use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

use super::*;

#[test]
fn rejected_installation_shuts_down_its_app_and_allows_fresh_entry() {
    let project = no_package_project();
    let mut backend = RuntimePlayBackend::new(&[]);
    let shutdowns = Arc::new(AtomicUsize::new(0));
    let observed = shutdowns.clone();
    let error = backend
        .enter_with(
            PlaySessionStart::new(&node_world_at(10.0), project.path()),
            move |app| {
                app.add_shutdown_hook("installed service", move |_| {
                    observed.fetch_add(1, Ordering::SeqCst);
                    Ok(())
                });
                Err(PlayError::backend("installation rejected"))
            },
        )
        .unwrap_err();

    assert!(error.to_string().contains("installation rejected"));
    assert_eq!(shutdowns.load(Ordering::SeqCst), 1);
    assert!(!backend.is_active());
    backend
        .enter(PlaySessionStart::new(&node_world_at(20.0), project.path()))
        .unwrap();
    assert_eq!(node_y(&backend.snapshot().unwrap()), 20.0);
    backend.exit().unwrap();
    assert_eq!(shutdowns.load(Ordering::SeqCst), 1);
}

#[test]
fn installation_and_shutdown_failures_both_reach_the_caller() {
    let project = no_package_project();
    let mut backend = RuntimePlayBackend::new(&[]);
    let shutdowns = Arc::new(AtomicUsize::new(0));
    let observed = shutdowns.clone();
    let error = backend
        .enter_with(
            PlaySessionStart::new(&node_world_at(10.0), project.path()),
            move |app| {
                app.add_shutdown_hook("installed service", move |_| {
                    observed.fetch_add(1, Ordering::SeqCst);
                    Err("installed service shutdown failed".into())
                });
                Err(PlayError::backend("installation rejected"))
            },
        )
        .unwrap_err();

    assert!(error.to_string().contains("installation rejected"));
    assert!(error.to_string().contains("installed service shutdown failed"));
    assert_eq!(shutdowns.load(Ordering::SeqCst), 1);
    assert!(!backend.is_active());
    backend.exit().unwrap();
    assert_eq!(shutdowns.load(Ordering::SeqCst), 1);
}
