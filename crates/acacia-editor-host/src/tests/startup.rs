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

fn write_render_project(root: &Path, packages: &str) {
    std::fs::write(
        root.join("acacia.toml"),
        format!(
            "[project]\nname = \"scene-view\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = [{packages}]\n"
        ),
    )
    .unwrap();
}

/// Open `project` the way the editor does up to its live services: prepare
/// the session, then hand the renderers the project configuration.
fn open_render_project(
    project: &Path,
    paths: &acacia_paths::AcaciaPaths,
) -> (EditorSession, crate::render_coordinator::VisibleRenderers) {
    use crate::{render_coordinator::VisibleRenderers, viewport_contract::ViewportRenderer};
    let prepared = prepare_editor(project, false).unwrap();
    assert!(prepared.failure.is_none(), "{:?}", prepared.failure);
    let mut session = prepared.session;
    let mut visible = VisibleRenderers {
        viewport: ViewportRenderer::new(64, 64),
        asset_preview: ViewportRenderer::new(1, 1),
        game_view: ViewportRenderer::new(1, 1),
    };
    let mut thumbnails = ViewportRenderer::new(1, 1);
    renderers::initialize_renderers(&mut session, &mut visible, &mut thumbnails, Some(paths));
    (session, visible)
}

/// Before the user has chosen a mode, the scene view opens in the mode the
/// project renders: 2D for a project that enables 2D rendering without 3D,
/// even while its scene holds nothing 2D, and 3D otherwise.
#[test]
fn the_scene_view_first_opens_in_the_mode_the_project_renders() {
    use crate::viewport_contract::ViewportViewMode;
    let state = tempfile::tempdir().unwrap();
    let paths = acacia_paths::AcaciaPaths::from_root(state.path());

    let project_2d = tempfile::tempdir().unwrap();
    write_render_project(project_2d.path(), "\"acacia-rendering2d\"");
    let (_, renderers) = open_render_project(project_2d.path(), &paths);
    assert_eq!(
        renderers.viewport.view_mode(),
        ViewportViewMode::D2,
        "a 2D-only project opens its scene view in 2D"
    );

    let project_3d = tempfile::tempdir().unwrap();
    write_render_project(
        project_3d.path(),
        "\"acacia-rendering2d\", \"acacia-rendering3d\"",
    );
    let (_, renderers) = open_render_project(project_3d.path(), &paths);
    assert_eq!(
        renderers.viewport.view_mode(),
        ViewportViewMode::D3,
        "a project that renders 3D opens its scene view in 3D"
    );
}

/// The mode the user picks is kept with the editor's other per-project view
/// state, outside the project and away from the recents file, and the scene
/// view comes back in it when the project reopens.
#[test]
fn the_chosen_scene_view_mode_is_restored_when_the_project_reopens() {
    use crate::{
        editor_services::{EditorServiceInputs, EditorServices},
        viewport_contract::{ViewportRenderer, ViewportViewMode},
    };
    let state = tempfile::tempdir().unwrap();
    let paths = acacia_paths::AcaciaPaths::from_root(state.path());
    let project = tempfile::tempdir().unwrap();
    write_render_project(
        project.path(),
        "\"acacia-rendering2d\", \"acacia-rendering3d\"",
    );
    let root = project.path().canonicalize().unwrap();

    let (session, renderers) = open_render_project(project.path(), &paths);
    assert_eq!(renderers.viewport.view_mode(), ViewportViewMode::D3);
    let (_, logs) = acacia_console::LogCollector::channel();
    let services = EditorServices::new(EditorServiceInputs {
        session: std::rc::Rc::new(std::cell::RefCell::new(session)),
        managed_editor: Default::default(),
        dock: acacia_editor::dock::controller::DockState::with_paths(paths.clone()),
        renderers,
        thumbnail_renderer: ViewportRenderer::new(1, 1),
        logs,
    })
    .unwrap();
    assert_eq!(
        services.set_viewport_view_mode(ViewportViewMode::D2.index()),
        Ok(ViewportViewMode::D2)
    );
    services.shutdown();
    drop(services);

    let saved = paths.scene_view_file(&root);
    assert!(
        saved.is_file(),
        "the chosen mode is saved for the project at {}",
        saved.display()
    );
    assert!(saved.starts_with(paths.project_state_dir(&root)));
    assert!(
        !saved.starts_with(&root),
        "the choice stays out of the project"
    );
    assert!(
        !paths.editor_recents_file().exists(),
        "the choice never goes to the recents file"
    );

    let (_, reopened) = open_render_project(project.path(), &paths);
    assert_eq!(
        reopened.viewport.view_mode(),
        ViewportViewMode::D2,
        "reopening the project restores the chosen mode"
    );

    let other = tempfile::tempdir().unwrap();
    write_render_project(
        other.path(),
        "\"acacia-rendering2d\", \"acacia-rendering3d\"",
    );
    let (_, other) = open_render_project(other.path(), &paths);
    assert_eq!(
        other.viewport.view_mode(),
        ViewportViewMode::D3,
        "another project keeps its own default"
    );
}
