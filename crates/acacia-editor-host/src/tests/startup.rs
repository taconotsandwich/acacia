use super::*;

#[test]
fn recovery_has_no_project_declarations_or_project_worker() {
    let temp = tempfile::tempdir().unwrap();
    let missing = temp.path().join("missing");
    let mut prepared = prepare_editor(&missing, false).unwrap();
    assert!(prepared.failure.as_ref().unwrap().contains("missing"));
    assert!(prepared.session.project_path().is_empty());
    assert!(!prepared.session.has_world());
    assert!(crate::import_watcher::build_import_watcher(&prepared.session).is_none());
    let mut dock = acacia_editor::dock::controller::DockState::new();
    initialize_dock(&mut prepared.session, &mut dock);
    assert!(!missing.exists());
    assert!(prepared
        .session
        .snapshot()
        .console_entries
        .iter()
        .any(|entry| entry.message.contains("Startup project failed")));
}

#[test]
fn strict_startup_returns_failure_instead_of_recovery() {
    let temp = tempfile::tempdir().unwrap();
    assert!(prepare_editor(&temp.path().join("missing"), true).is_err());
}

#[test]
fn malformed_project_recovers_without_loading_its_extensions() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join("acacia.toml"), "invalid [").unwrap();
    let prepared = prepare_editor(project.path(), false).unwrap();
    assert!(prepared.failure.is_some());
    assert!(prepared.session.project_path().is_empty());
}

#[test]
fn unavailable_extensions_leave_the_project_open_for_rebuilding() {
    let project = tempfile::tempdir().unwrap();
    let plugin = project.path().join("plugin");
    let script_api = plugin.join("script-api");
    std::fs::create_dir_all(plugin.join("src")).unwrap();
    std::fs::create_dir_all(script_api.join("src")).unwrap();
    std::fs::write(plugin.join("src/lib.rs"), "").unwrap();
    std::fs::write(script_api.join("src/lib.rs"), "").unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = \"rebuildable\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n[native_plugins]\nfixture = { path = \"plugin\", importers = false }\n",
    ).unwrap();
    std::fs::write(
        plugin.join("Cargo.toml"),
        "[package]\nname = \"fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[workspace]\n[dependencies]\nacacia-script-rs = { path = \"script-api\" }\n",
    ).unwrap();
    std::fs::write(
        script_api.join("Cargo.toml"),
        "[package]\nname = \"acacia-script-rs\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    let images = acacia_project::native_plugins::play_image::image_root(project.path());
    std::fs::create_dir_all(&images).unwrap();
    std::fs::write(images.join("current.json"), "invalid cached publication").unwrap();

    let prepared = prepare_editor(project.path(), false).unwrap();
    assert!(prepared.failure.is_none());
    assert_eq!(
        Path::new(prepared.session.project_path()),
        project.path().canonicalize().unwrap()
    );
    let services = services_for_session(prepared.session);
    services.initialize_extensions(false).unwrap();
    assert!(services.managed_editor().borrow().windows.is_empty());
    assert!(services
        .session()
        .borrow()
        .snapshot()
        .console_entries
        .iter()
        .any(|entry| {
            entry
                .message
                .contains("Project editor extensions are unavailable")
                && entry.message.contains("Rebuild")
        }));
    services.shutdown_with_host();
    let services = services_for_session(prepare_editor(project.path(), true).unwrap().session);
    assert!(services.initialize_extensions(true).is_err());
}

pub(crate) fn services_for_session(
    session: EditorSession,
) -> std::rc::Rc<crate::editor_services::EditorServices> {
    use crate::{
        editor_services::{EditorServiceInputs, EditorServices},
        render_coordinator::VisibleRenderers,
        viewport_contract::ViewportRenderer,
    };
    let (_, logs) = acacia_console::LogCollector::channel();
    std::rc::Rc::new(
        EditorServices::new(EditorServiceInputs {
            session: std::rc::Rc::new(std::cell::RefCell::new(session)),
            managed_editor: Default::default(),
            dock: acacia_editor::dock::controller::DockState::new(),
            renderers: VisibleRenderers {
                viewport: ViewportRenderer::new(1, 1),
                asset_preview: ViewportRenderer::new(1, 1),
                game_view: ViewportRenderer::new(1, 1),
            },
            thumbnail_renderer: ViewportRenderer::new(1, 1),
            logs,
        })
        .unwrap(),
    )
}
