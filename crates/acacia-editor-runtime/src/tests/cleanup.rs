use super::*;

#[test]
fn panic_in_scripted_step_runs_cleanup_and_shutdown() {
    use acacia_ecs::system::param::ResMut;
    use acacia_ecs::{Phase, Resource};

    struct PanicMarker;
    impl Resource for PanicMarker {}
    struct CleanupProbe {
        calls: Arc<AtomicUsize>,
        fail: Arc<AtomicBool>,
    }
    impl Resource for CleanupProbe {}

    fn boom_system(_m: ResMut<PanicMarker>) {
        panic!("script went boom");
    }

    fn managed_cleanup(world: &mut acacia_ecs::World) -> Result<(), String> {
        let probe = world.resource::<CleanupProbe>();
        probe.calls.fetch_add(1, Ordering::SeqCst);
        if probe.fail.load(Ordering::SeqCst) {
            Err("injected panic cleanup failure".to_string())
        } else {
            Ok(())
        }
    }

    let project = no_package_project();
    let world = node_world_at(10.0);
    let mut backend = RuntimePlayBackend::new(&[]);
    backend.enter(&world, project.path()).unwrap();
    assert!(backend.is_active());

    let cleanup_calls = Arc::new(AtomicUsize::new(0));
    let cleanup_fails = Arc::new(AtomicBool::new(true));
    let shutdown_calls = Arc::new(AtomicUsize::new(0));

    // Inject a panicking system into the live session's app, then step. The
    // Layer-1 guard must catch it rather than abort the test process.
    {
        let session = backend
            .session
            .as_mut()
            .expect("session active after enter");
        session.app.add_resource(PanicMarker);
        session.app.add_resource(CleanupProbe {
            calls: cleanup_calls.clone(),
            fail: cleanup_fails.clone(),
        });
        session.app.add_system(Phase::Update, boom_system);
        session.app.set_managed_cleanup_for_tests(managed_cleanup);
        session.scripting = Some(ScriptingState::default());
        let shutdown_calls = shutdown_calls.clone();
        session
            .app
            .add_shutdown_hook("panic-cleanup-test-counter", move |_| {
                shutdown_calls.fetch_add(1, Ordering::SeqCst);
                Ok(())
            });
    }

    let err = backend
        .step(1)
        .expect_err("a panicking tick must yield Err, not abort");
    assert!(
        matches!(err, PlayError::Backend(_)),
        "expected a Backend error carrying the panic, got {err:?}"
    );

    assert!(backend.is_active());
    assert!(backend.scripts_loaded());
    assert!(backend.session.is_none());
    assert!(backend.cleanup_pending.is_some());
    assert_eq!(cleanup_calls.load(Ordering::SeqCst), 1);
    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 0);
    assert!(matches!(backend.step(1), Err(PlayError::Backend(_))));
    assert_eq!(cleanup_calls.load(Ordering::SeqCst), 1);

    cleanup_fails.store(false, Ordering::SeqCst);
    backend
        .exit()
        .expect("exit should retry poisoned-session cleanup");
    assert!(!backend.is_active());
    assert_eq!(cleanup_calls.load(Ordering::SeqCst), 2);
    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 1);

    backend
        .exit()
        .expect("finished panic cleanup is idempotent");
    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 1);
}

#[test]
fn failed_cleanup_is_retained_retried_and_blocks_session_driving() {
    use acacia_ecs::Resource;

    struct CleanupControl {
        calls: Arc<AtomicUsize>,
        fail: Arc<AtomicBool>,
    }
    impl Resource for CleanupControl {}

    fn managed_cleanup(world: &mut acacia_ecs::World) -> Result<(), String> {
        let control = world.resource::<CleanupControl>();
        control.calls.fetch_add(1, Ordering::SeqCst);
        if control.fail.load(Ordering::SeqCst) {
            Err("injected cleanup failure".to_string())
        } else {
            Ok(())
        }
    }

    let project = no_package_project();
    let world = node_world_at(10.0);
    let mut backend = RuntimePlayBackend::new(&[]);
    backend.enter(&world, project.path()).unwrap();

    let cleanup_calls = Arc::new(AtomicUsize::new(0));
    let cleanup_fails = Arc::new(AtomicBool::new(true));
    let shutdown_calls = Arc::new(AtomicUsize::new(0));
    {
        let session = backend
            .session
            .as_mut()
            .expect("session active after enter");
        session.app.add_resource(CleanupControl {
            calls: cleanup_calls.clone(),
            fail: cleanup_fails.clone(),
        });
        session.app.set_managed_cleanup_for_tests(managed_cleanup);
        let shutdown_calls = shutdown_calls.clone();
        session
            .app
            .add_shutdown_hook("retry-cleanup-test-counter", move |_| {
                shutdown_calls.fetch_add(1, Ordering::SeqCst);
                Ok(())
            });
    }

    let error = backend
        .exit()
        .expect_err("failed managed cleanup must retain the session owner");
    assert!(matches!(error, PlayError::Backend(_)));
    assert!(backend.is_active());
    assert!(!backend.scripts_loaded());
    assert!(backend.session.is_none());
    assert!(backend.cleanup_pending.is_some());
    assert_eq!(cleanup_calls.load(Ordering::SeqCst), 1);
    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 0);

    assert!(matches!(backend.step(1), Err(PlayError::Backend(_))));
    assert!(matches!(backend.snapshot(), Err(PlayError::Backend(_))));
    assert!(matches!(
        backend.set_viewport(PlayViewport::default()),
        Err(PlayError::Backend(_))
    ));
    assert!(matches!(backend.input_state(), Err(PlayError::Backend(_))));
    assert!(matches!(
        backend.ui_canvas_snapshots(),
        Err(PlayError::Backend(_))
    ));
    assert!(matches!(
        backend.enter(&world, project.path()),
        Err(PlayError::Backend(_))
    ));
    assert_eq!(cleanup_calls.load(Ordering::SeqCst), 1);

    cleanup_fails.store(false, Ordering::SeqCst);
    backend
        .exit()
        .expect("a later exit should retry and complete cleanup");
    assert!(!backend.is_active());
    assert!(backend.cleanup_pending.is_none());
    assert_eq!(cleanup_calls.load(Ordering::SeqCst), 2);
    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 1);

    backend.exit().expect("completed cleanup is idempotent");
    assert_eq!(cleanup_calls.load(Ordering::SeqCst), 2);
    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 1);
}

#[test]
fn terminal_app_shutdown_failure_releases_the_backend_session() {
    let project = no_package_project();
    let world = node_world_at(10.0);
    let mut backend = RuntimePlayBackend::new(&[]);
    backend.enter(&world, project.path()).unwrap();

    let shutdown_calls = Arc::new(AtomicUsize::new(0));
    {
        let observed_shutdowns = shutdown_calls.clone();
        backend
            .session
            .as_mut()
            .expect("session active after enter")
            .app
            .add_shutdown_hook("terminal-backend-failure", move |_| {
                observed_shutdowns.fetch_add(1, Ordering::SeqCst);
                Err("injected terminal shutdown failure".to_string())
            });
    }

    let error = backend
        .exit()
        .expect_err("App shutdown failure must be surfaced");

    assert!(
        error
            .to_string()
            .contains("injected terminal shutdown failure"),
        "got: {error}"
    );
    assert!(!backend.is_active());
    assert!(backend.session.is_none());
    assert!(backend.cleanup_pending.is_none());
    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 1);

    backend.exit().expect("terminal failure released ownership");
    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 1);
}

#[test]
fn failed_enter_finalization_combines_terminal_failure_and_retains_only_cleanup() {
    fn cleanup_fails(_world: &mut acacia_ecs::World) -> Result<(), String> {
        Err("injected enter cleanup failure".to_string())
    }

    fn cleanup_succeeds(_world: &mut acacia_ecs::World) -> Result<(), String> {
        Ok(())
    }

    let shutdown_calls = Arc::new(AtomicUsize::new(0));
    let mut app = App::new();
    let observed_shutdowns = shutdown_calls.clone();
    app.add_shutdown_hook("enter-terminal-failure", move |_| {
        observed_shutdowns.fetch_add(1, Ordering::SeqCst);
        Err("injected enter shutdown failure".to_string())
    });
    let app = OwnedApp::new(app);
    let mut backend = RuntimePlayBackend::new(&[]);

    let error = backend.finish_failed_enter(
        app,
        false,
        PlayError::backend("injected enter preparation failure"),
    );
    let message = error.to_string();

    assert!(
        message.contains("injected enter preparation failure"),
        "got: {message}"
    );
    assert!(
        message.contains("injected enter shutdown failure"),
        "got: {message}"
    );
    assert!(!backend.is_active());
    assert!(backend.cleanup_pending.is_none());
    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 1);

    let mut app = OwnedApp::new(App::new());
    app.set_managed_cleanup_for_tests(cleanup_fails);
    let error = backend.finish_failed_enter(
        app,
        false,
        PlayError::backend("injected retryable enter failure"),
    );

    assert!(
        error.to_string().contains("injected enter cleanup failure"),
        "got: {error}"
    );
    assert!(backend.is_active());
    assert!(backend.cleanup_pending.is_some());

    backend
        .cleanup_pending
        .as_mut()
        .expect("retryable enter cleanup is retained")
        .app
        .set_managed_cleanup_for_tests(cleanup_succeeds);
    backend.exit().expect("retained cleanup can be retried");
    assert!(!backend.is_active());
}

#[test]
fn cleanup_retry_that_reaches_shutdown_failure_releases_the_session() {
    use acacia_ecs::Resource;

    struct CleanupControl {
        calls: Arc<AtomicUsize>,
        fail: Arc<AtomicBool>,
    }
    impl Resource for CleanupControl {}

    fn managed_cleanup(world: &mut acacia_ecs::World) -> Result<(), String> {
        let control = world.resource::<CleanupControl>();
        control.calls.fetch_add(1, Ordering::SeqCst);
        if control.fail.load(Ordering::SeqCst) {
            Err("injected retryable cleanup failure".to_string())
        } else {
            Ok(())
        }
    }

    let project = no_package_project();
    let world = node_world_at(10.0);
    let mut backend = RuntimePlayBackend::new(&[]);
    backend.enter(&world, project.path()).unwrap();

    let cleanup_calls = Arc::new(AtomicUsize::new(0));
    let cleanup_fails = Arc::new(AtomicBool::new(true));
    let shutdown_calls = Arc::new(AtomicUsize::new(0));
    {
        let session = backend
            .session
            .as_mut()
            .expect("session active after enter");
        session.app.add_resource(CleanupControl {
            calls: cleanup_calls.clone(),
            fail: cleanup_fails.clone(),
        });
        session.app.set_managed_cleanup_for_tests(managed_cleanup);
        let observed_shutdowns = shutdown_calls.clone();
        session
            .app
            .add_shutdown_hook("retry-terminal-failure", move |_| {
                observed_shutdowns.fetch_add(1, Ordering::SeqCst);
                Err("injected shutdown failure after cleanup".to_string())
            });
    }

    backend
        .exit()
        .expect_err("first cleanup attempt must remain retryable");
    assert!(backend.is_active());
    assert!(backend.cleanup_pending.is_some());
    assert_eq!(cleanup_calls.load(Ordering::SeqCst), 1);
    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 0);

    cleanup_fails.store(false, Ordering::SeqCst);
    let error = backend
        .exit()
        .expect_err("terminal App shutdown failure must be surfaced after cleanup");

    assert!(
        error
            .to_string()
            .contains("injected shutdown failure after cleanup"),
        "got: {error}"
    );
    assert!(!backend.is_active());
    assert!(backend.cleanup_pending.is_none());
    assert_eq!(cleanup_calls.load(Ordering::SeqCst), 2);
    assert_eq!(shutdown_calls.load(Ordering::SeqCst), 1);
}
