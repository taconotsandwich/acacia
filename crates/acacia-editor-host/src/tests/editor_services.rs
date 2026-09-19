use super::*;
use crate::test_play_backend::Backend;

fn services() -> EditorServices {
    let (_, logs) = acacia_console::LogCollector::channel();
    EditorServices::new(EditorServiceInputs {
        session: Rc::new(RefCell::new(crate::test_play_backend::session(
            Backend::default(),
        ))),
        managed_editor: Rc::default(),
        dock: DockState::new(),
        renderers: VisibleRenderers {
            viewport: ViewportRenderer::new(1, 1),
            asset_preview: ViewportRenderer::new(1, 1),
            game_view: ViewportRenderer::new(1, 1),
        },
        thumbnail_renderer: ViewportRenderer::new(1, 1),
        logs,
    })
    .unwrap()
}

#[test]
fn shutdown_stops_play_and_rejects_work_while_session_handles_survive() {
    let services = services();
    let session = Rc::clone(services.session());
    session
        .borrow_mut()
        .install_play_backend(Backend::default())
        .unwrap();
    session.borrow_mut().enter_play_mode().unwrap();
    assert!(session.borrow().play_backend_active());
    services.shutdown();
    services.shutdown();
    assert!(!session.borrow().play_backend_active());
    assert!(session.borrow().play_session_state().can_enter());
    let build = services
        .background()
        .start_script_build(&mut session.borrow_mut(), true);
    assert!(!build.worker_started);
    assert!(!build.result.is_success());
    drop(services);
    assert!(session.borrow().has_world());
}

#[test]
fn dropping_services_stops_an_active_session_without_explicit_shutdown() {
    let services = services();
    let session = Rc::clone(services.session());
    session
        .borrow_mut()
        .install_play_backend(Backend::default())
        .unwrap();
    session.borrow_mut().enter_play_mode().unwrap();
    drop(services);
    assert!(!session.borrow().play_backend_active());
    assert!(session.borrow().play_session_state().can_enter());
}

#[test]
fn console_and_profiler_actions_publish_results_into_the_shared_session() {
    let services = services();
    let before = services.session().borrow().snapshot().console_entries.len();
    services.submit_console_command("  ");
    assert_eq!(
        services.session().borrow().snapshot().console_entries.len(),
        before
    );
    services.submit_console_command("  command-that-does-not-exist  ");
    let snapshot = services.session().borrow().snapshot();
    assert!(snapshot
        .console_entries
        .iter()
        .any(|entry| entry.message == "> command-that-does-not-exist"));
    services.select_profiler_frame(42);
    assert_eq!(
        services.session().borrow().presentation().profiler.selected,
        Some(42)
    );
    assert!(
        !services
            .session()
            .borrow()
            .presentation()
            .profiler
            .follow_live
    );
    services.follow_live_profiler(true);
    services.set_profiling_enabled(false);
    let profiler = services.session().borrow().presentation().profiler.clone();
    assert!(profiler.follow_live && !profiler.enabled);
    let directory = tempfile::tempdir().unwrap();
    services.export_trace(
        services.prepare_trace_export(),
        &directory.path().join("missing/profile.json"),
    );
    assert!(services
        .session()
        .borrow()
        .snapshot()
        .console_entries
        .iter()
        .any(|entry| entry.message.contains("Failed to write trace")));
    services.export_trace(
        services.prepare_trace_export(),
        &directory.path().join("profile.json"),
    );
    let json = std::fs::read_to_string(directory.path().join("profile.json")).unwrap();
    serde_json::from_str::<serde_json::Value>(&json).unwrap();
    services.shutdown();
}
