use super::*;

#[test]
fn double_enter_and_inactive_calls_error() {
    let project = no_package_project();
    let world = node_world_at(5.0);
    let mut backend = RuntimePlayBackend::new(&[]);

    // step/snapshot before enter are errors.
    assert!(matches!(backend.step(1), Err(PlayError::NotActive)));
    assert!(matches!(backend.snapshot(), Err(PlayError::NotActive)));

    backend.enter(PlaySessionStart::new(&world, project.path())).unwrap();
    assert!(matches!(
        backend.enter(PlaySessionStart::new(&world, project.path())),
        Err(PlayError::AlreadyActive)
    ));

    let shutdown_calls = Arc::new(AtomicUsize::new(0));
    {
        let shutdown_calls = shutdown_calls.clone();
        backend
            .session
            .as_mut()
            .expect("session remains active")
            .app
            .add_shutdown_hook("double-exit-test-counter", move |_| {
                shutdown_calls.fetch_add(1, Ordering::SeqCst);
                Ok(())
            });
    }
    backend.exit().unwrap();
    backend.exit().unwrap();
    assert!(!backend.is_active());
    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 1);
    assert!(matches!(backend.snapshot(), Err(PlayError::NotActive)));
}
