#[test]
fn editor_application_is_the_sole_lifecycle_root() {
    let app_root = include_str!("../../app.rs")
        .split("\n#[cfg(test)]\nmod tests;")
        .next()
        .expect("app root source prefix");
    let application = include_str!("../../app/application.rs");
    let app_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/app");

    assert!(
        app_root.contains("mod application;"),
        "app root must register the cohesive application lifecycle module"
    );
    assert!(
        app_root.contains("use self::application::EditorApplication;")
            && app_root.contains("match EditorApplication::new() {")
            && app_root.contains("application.run()"),
        "public app entry point must delegate exclusively to EditorApplication"
    );
    assert!(
        !app_root.contains("MainWindow::new()?")
            && !app_root.contains("LiveEndpoint::start(")
            && !app_root.contains("window.run()"),
        "the app facade must not retain lifecycle ownership"
    );
    assert!(
        !app_dir.join("bootstrap.rs").exists()
            && !app_dir.join("startup_context.rs").exists()
            && !app_root.contains("mod bootstrap;")
            && !app_root.contains("mod startup_context;"),
        "the atomic lifecycle cutover must not retain split bootstrap or startup-context layers"
    );
    assert!(
        application
            .matches("pub(super) struct EditorApplication")
            .count()
            == 1
            && application.contains("impl EditorApplication {")
            && application.contains("pub(super) fn new()")
            && application.contains("pub(super) fn run(mut self)"),
        "one concrete EditorApplication must own construction and execution"
    );
    assert!(
        application.contains("let window = MainWindow::new()?;")
            && application.contains("let (host, session) = build_startup_editor(")
            && application.contains("LiveEndpoint::start(")
            && application.contains("window\n            .run()"),
        "EditorApplication must own startup, remote control, and the UI run loop"
    );
    assert!(
        application.contains("self.shutdown();\n        result")
            && application.contains("impl Drop for EditorApplication")
            && application.contains("self.shutdown();"),
        "normal and fallback teardown must converge on the same application shutdown"
    );
    assert!(
        application.contains("state: Option<ApplicationState>")
            && application.contains("window: Option<MainWindow>")
            && application.contains("live_endpoint: Option<LiveEndpoint>"),
        "the application aggregate must retain its lifecycle-owned state"
    );
    assert!(
        application.contains(".install_play_backend(PlayChild::new())"),
        "the session must uniquely own the play child that serves the visible runtime"
    );
    assert!(
        application.contains(
            "sync_play_session_state(\n            &window,\n            ui.floating_windows(),\n            session.borrow().play_session_state(),\n        )"
        ),
        "the shell must project play state from the session"
    );
    assert!(
        !application.contains("Rc::new(RefCell::new(PlaySessionState::Stopped))")
            && !application.contains("Rc<RefCell<PlayChild>>")
            && !application.contains("Rc<RefCell<EditorApplication>>"),
        "the shell must not create a second play authority"
    );
}
