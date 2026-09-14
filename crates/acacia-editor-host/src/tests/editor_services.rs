use super::*;
use crate::test_play_backend::Backend;

fn services(project: &std::path::Path) -> EditorServices {
    let (_, logs) = acacia_console::LogCollector::channel();
    EditorServices::new(EditorServiceInputs {
        session: Rc::new(RefCell::new(crate::test_play_backend::session(
            Backend::default(),
        ))),
        project_root: Rc::new(project.to_owned()),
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
    let project = tempfile::tempdir().unwrap();
    let services = services(project.path());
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
    let project = tempfile::tempdir().unwrap();
    let services = services(project.path());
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
