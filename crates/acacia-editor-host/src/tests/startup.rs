use super::*;
use crate::editor_services::fixture::services_for_session;
use acacia_editor_test_support::projects::write_render_project;

#[test]
fn recovery_has_no_project_declarations_or_project_worker() {
    let temp = tempfile::tempdir().unwrap();
    let missing = temp.path().join("missing");
    let mut prepared = prepare_editor(&missing, false, None, &|_| {}).unwrap();
    assert!(
        matches!(
            prepared.failure.as_ref(),
            Some(EditorStartupError::Open(ProjectOpenError::OpenProject { path, source }))
                if *path == missing
                    && matches!(
                        source.as_ref(),
                        acacia_editor::project::EditorProjectError::InvalidPath(dir)
                            if dir == &missing.display().to_string()
                    )
        ),
        "{:?}",
        prepared.failure
    );
    assert!(prepared.session.project_path().is_empty());
    assert!(!prepared.session.has_world());
    assert!(crate::import_watcher::build_import_watcher(&prepared.session).is_none());
    let mut dock = acacia_editor::dock::controller::DockState::new();
    initialize_dock(&mut prepared.session, &mut dock);
    assert!(!missing.exists());
    assert!(
        prepared
            .session
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message.contains("Startup project failed"))
    );
}

#[test]
fn strict_startup_returns_failure_instead_of_recovery() {
    let temp = tempfile::tempdir().unwrap();
    assert!(prepare_editor(&temp.path().join("missing"), true, None, &|_| {}).is_err());
}

#[test]
fn extensions_report_their_step_and_then_the_layout_step() {
    let _lock = crate::managed_editor::fixture::MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let temp = tempfile::tempdir().unwrap();
    let prepared = prepare_editor(&temp.path().join("missing"), false, None, &|_| {}).unwrap();
    let services = services_for_session(prepared.session);
    let events = std::cell::RefCell::new(Vec::new());

    services
        .initialize_extensions(false, &|event| events.borrow_mut().push(event))
        .unwrap();

    services.shutdown_with_host();
    let events = events.into_inner();
    let steps: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            StartupEvent::Step { step, .. } => Some(*step),
            _ => None,
        })
        .collect();
    assert_eq!(steps, [StartupStep::Extensions, StartupStep::Layout]);
    assert_eq!(
        events.get(1),
        Some(&StartupEvent::Item {
            done: 0,
            total: Some(2),
            label: "editor declarations".into(),
        })
    );
}

#[test]
fn malformed_project_recovers_without_loading_its_extensions() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join("acacia.toml"), "invalid [").unwrap();
    let prepared = prepare_editor(project.path(), false, None, &|_| {}).unwrap();
    assert!(prepared.failure.is_some());
    assert!(prepared.session.project_path().is_empty());
}

/// The session shows the recent projects of the launcher it is given, and
/// without one it keeps no list. The editor writes none of the launcher's files.
#[cfg(unix)]
#[test]
fn startup_shows_the_recent_projects_only_of_the_launcher_it_is_given() {
    let state = tempfile::tempdir().unwrap();
    let paths = acacia_paths::AcaciaPaths::from_root(state.path());
    let acacia = state.path().join("acacia");
    let listed = r#"[{"path":"/work/forest","name":"forest","lastOpened":"2026-01-01T00:00:00Z"}]"#;
    acacia_process_supervisor::write_executable(&acacia, format!("#!/bin/sh\necho '{listed}'\n").as_bytes()).unwrap();
    let project = tempfile::tempdir().unwrap();
    write_render_project(project.path(), "\"acacia-rendering2d\", \"acacia-rendering3d\"");

    let without = prepare_editor(project.path(), true, None, &|_| {}).unwrap();
    assert!(without.session.recent_projects().is_empty());

    let launcher = crate::launcher::CliLauncher::new(acacia, &paths);
    let with = prepare_editor(project.path(), true, Some(launcher), &|_| {}).unwrap();
    let mut with = with;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while with.session.recent_projects().is_empty() && std::time::Instant::now() < deadline {
        with.session.reread_recent_projects();
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let recents = with.session.recent_projects();
    assert_eq!(recents.len(), 1, "{recents:?}");
    assert_eq!(recents[0].name, "forest");
    assert!(!paths.launcher_state_file().exists());
}

#[test]
fn unavailable_extensions_leave_the_project_open_for_rebuilding() {
    let _lock = crate::managed_editor::fixture::MANAGED_TEST_LOCK
        .lock()
        .unwrap_or_else(|error| error.into_inner());
    let project = tempfile::tempdir().unwrap();
    let plugin = project.path().join("plugin");
    let script_api = plugin.join("script-api");
    std::fs::create_dir_all(plugin.join("src")).unwrap();
    std::fs::create_dir_all(script_api.join("src")).unwrap();
    std::fs::create_dir_all(script_api.join("script-rs/src")).unwrap();
    std::fs::write(script_api.join("script-rs/src/lib.rs"), "").unwrap();
    std::fs::write(
        script_api.join("script-rs/Cargo.toml"),
        "[package]\nname = \"acacia-script-rs\"\nversion = \"0.0.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(plugin.join("src/lib.rs"), "").unwrap();
    std::fs::write(script_api.join("src/lib.rs"), "").unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = \"rebuildable\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n[native_plugins]\nfixture = { path = \"plugin\", importers = false }\n",
    ).unwrap();
    std::fs::write(
        plugin.join("Cargo.toml"),
        "[package]\nname = \"fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[dependencies]\nacacia = { path = \"script-api\", features = [\"script\"] }\n",
    ).unwrap();
    std::fs::write(
        script_api.join("Cargo.toml"),
        "[package]\nname = \"acacia\"\nversion = \"0.1.0\"\nedition = \"2021\"\n\
         [dependencies]\nacacia-script-rs = { path = \"script-rs\", optional = true }\n\
         [features]\nscript = [\"dep:acacia-script-rs\"]\n",
    )
    .unwrap();
    acacia_project::cargo_workspace::write_default(project.path(), &["plugin"]).unwrap();
    let images = acacia_project::native_plugins::play_image::image_root(project.path());
    std::fs::create_dir_all(&images).unwrap();
    std::fs::write(images.join("current.json"), "invalid cached publication").unwrap();

    let prepared = prepare_editor(project.path(), false, None, &|_| {}).unwrap();
    assert!(prepared.failure.is_none());
    assert_eq!(
        Path::new(prepared.session.project_path()),
        project.path().canonicalize().unwrap()
    );
    let services = services_for_session(prepared.session);
    services.initialize_extensions(false, &|_| {}).unwrap();
    assert!(services.managed_editor().borrow().windows.is_empty());
    assert!(
        services
            .session()
            .borrow()
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| {
                entry.message.contains("Project editor extensions are unavailable") && entry.message.contains("Rebuild")
            })
    );
    services.shutdown_with_host();
    let services = services_for_session(prepare_editor(project.path(), true, None, &|_| {}).unwrap().session);
    assert!(services.initialize_extensions(true, &|_| {}).is_err());
}

fn open_render_project(
    project: &Path,
    paths: &acacia_paths::AcaciaPaths,
) -> (EditorSession, crate::world_view::WorldViews) {
    let prepared = prepare_editor(project, false, None, &|_| {}).unwrap();
    assert!(prepared.failure.is_none(), "{:?}", prepared.failure);
    let mut session = prepared.session;
    let mut views = crate::world_view::WorldViews {
        viewport: Box::new(crate::test_support::world_view::TestWorldView::new(64, 64)),
        asset_preview: Box::new(crate::test_support::world_view::TestWorldView::new(1, 1)),
        game_view: Box::new(crate::test_support::world_view::TestWorldView::new(1, 1)),
        thumbnails: Box::new(crate::test_support::world_view::TestWorldView::new(1, 1)),
    };
    renderers::initialize_renderers(&mut session, &mut views, Some(paths));
    (session, views)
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
    write_render_project(project_3d.path(), "\"acacia-rendering2d\", \"acacia-rendering3d\"");
    let (_, renderers) = open_render_project(project_3d.path(), &paths);
    assert_eq!(
        renderers.viewport.view_mode(),
        ViewportViewMode::D3,
        "a project that renders 3D opens its scene view in 3D"
    );
}

/// The mode the user picks is kept with the editor's other per-project view
/// state, outside the project and away from the launcher's project list, and
/// the scene view comes back in it when the project reopens.
#[test]
fn the_chosen_scene_view_mode_is_restored_when_the_project_reopens() {
    use crate::{
        editor_services::{EditorServiceInputs, EditorServices},
        viewport_contract::ViewportViewMode,
    };
    let state = tempfile::tempdir().unwrap();
    let paths = acacia_paths::AcaciaPaths::from_root(state.path());
    let project = tempfile::tempdir().unwrap();
    write_render_project(project.path(), "\"acacia-rendering2d\", \"acacia-rendering3d\"");
    let root = project.path().canonicalize().unwrap();

    let (session, renderers) = open_render_project(project.path(), &paths);
    assert_eq!(renderers.viewport.view_mode(), ViewportViewMode::D3);
    let (_, logs) = acacia_console::LogCollector::channel();
    let services = EditorServices::new(EditorServiceInputs {
        session: std::rc::Rc::new(std::cell::RefCell::new(session)),
        managed_editor: Default::default(),
        dock: acacia_editor::dock::controller::DockState::with_paths(paths.clone()),
        world_views: Some(renderers),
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
    assert!(!saved.starts_with(&root), "the choice stays out of the project");
    assert!(
        !paths.launcher_state_file().exists(),
        "the choice never goes to the launcher's list"
    );

    let (_, reopened) = open_render_project(project.path(), &paths);
    assert_eq!(
        reopened.viewport.view_mode(),
        ViewportViewMode::D2,
        "reopening the project restores the chosen mode"
    );

    let other = tempfile::tempdir().unwrap();
    write_render_project(other.path(), "\"acacia-rendering2d\", \"acacia-rendering3d\"");
    let (_, other) = open_render_project(other.path(), &paths);
    assert_eq!(
        other.viewport.view_mode(),
        ViewportViewMode::D3,
        "another project keeps its own default"
    );
}

/// A saved scene view file of another version, or without one, is refused
/// and the error says which.
#[test]
fn a_scene_view_file_of_another_version_is_refused() {
    let state = tempfile::tempdir().unwrap();
    let paths = acacia_paths::AcaciaPaths::from_root(state.path());
    let project = tempfile::tempdir().unwrap();
    let root = project.path().canonicalize().unwrap();
    let saved = paths.scene_view_file(&root);
    std::fs::create_dir_all(saved.parent().unwrap()).unwrap();
    use crate::scene_view_mode::SCENE_VIEW_SCHEMA;
    let unsupported = SCENE_VIEW_SCHEMA + 1;
    for (text, detail) in [
        (
            format!("schema = {unsupported}\nmode = \"3d\"\n"),
            format!("unsupported version {unsupported}; expected {SCENE_VIEW_SCHEMA}"),
        ),
        ("mode = \"3d\"\n".to_string(), "version is missing".to_string()),
    ] {
        std::fs::write(&saved, text).unwrap();
        let error = crate::scene_view_mode::load(&paths, &root).unwrap_err();
        assert_eq!(
            error.to_string(),
            format!("scene view state {}: {detail}", saved.display())
        );
    }
}

#[test]
fn configure_viewport_project_assets_sets_project_root_when_import_store_mount_fails() {
    let project = tempfile::tempdir().unwrap();
    let mut view = crate::test_support::world_view::TestWorldView::new(1, 1);
    view.fail_import_store_mount = true;

    let error = crate::viewport_startup::configure_viewport_project_assets(&mut view, project.path())
        .expect_err("a failing import store mount must still be reported");
    assert!(
        matches!(
            error,
            crate::viewport_startup::ViewportStartupError::MountProjectImports(_)
        ),
        "{error}"
    );
    assert!(
        error.to_string().contains("failed to mount viewport project imports"),
        "{error}"
    );
    assert_eq!(view.project_root.as_deref(), Some(project.path()));
}

#[test]
fn initialize_renderers_sets_project_root_when_project_omits_rendering() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = \"no-render\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let expected = project.path().canonicalize().unwrap();
    let mut state = acacia_editor::state::EditorState::default();
    state.set_project("no-render", expected.display().to_string(), "Loaded");
    let mut session = EditorSession::from_state(state);
    let mut views = crate::world_view::WorldViews {
        viewport: Box::new(crate::test_support::world_view::TestWorldView::new(1, 1)),
        asset_preview: Box::new(crate::test_support::world_view::TestWorldView::new(1, 1)),
        game_view: Box::new(crate::test_support::world_view::TestWorldView::new(1, 1)),
        thumbnails: Box::new(crate::test_support::world_view::TestWorldView::new(1, 1)),
    };
    renderers::initialize_renderers(&mut session, &mut views, None);

    // Every view received the project root rather than staying rootless; verify
    // through `reload_world` with an instanced node that it never reports an
    // unset project root.
    let instanced = acacia_node::NodeFile {
        header: acacia_node::NodeHeader {
            id: uuid::Uuid::from_u128(0x100),
            name: "main".into(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: acacia_node::NodeSettings::default(),
        },
        nodes: vec![acacia_node::NodeData {
            id: uuid::Uuid::from_u128(0x101),
            name: "Inst".into(),
            order: 0,
            parent: None,
            dimension: Some("3d".into()),
            transform_3d: Some(acacia_node::TransformData3D::default()),
            transform_2d: None,
            components: acacia_binary::Table::new(),
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: Some("assets/models/missing.fbx#node.acacia".into()),
            overrides: None,
        }],
    };
    for (name, view) in [
        ("viewport", &mut *views.viewport),
        ("game_view", &mut *views.game_view),
        ("asset_preview", &mut *views.asset_preview),
        ("thumbnails", &mut *views.thumbnails),
    ] {
        let error = view.reload_world(&instanced).unwrap_err();
        assert!(
            matches!(
                error,
                crate::world_view::WorldViewError::ImportStoreLoad(_)
                    | crate::world_view::WorldViewError::NodeInstanceExpansion(_)
            ),
            "{name} stayed rootless for project {}: {error}",
            expected.display()
        );
    }
}

#[test]
fn missing_editor_import_manifest_reports_waiting_state_without_error() {
    crate::initialize_editor_registry();
    let mut session = EditorSession::from_state(acacia_editor::state::EditorState::default());
    let mut views = crate::world_view::WorldViews {
        viewport: Box::new(crate::test_support::world_view::TestWorldView::new(1, 1)),
        asset_preview: Box::new(crate::test_support::world_view::TestWorldView::new(1, 1)),
        game_view: Box::new(crate::test_support::world_view::TestWorldView::new(1, 1)),
        thumbnails: Box::new(crate::test_support::world_view::TestWorldView::new(1, 1)),
    };

    renderers::apply_compiled_world_view_renderer(
        &mut session,
        &mut views,
        Err(crate::world_view::WorldViewError::MissingEditorImportManifest),
    );

    let entries = session.snapshot().console_entries;
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert_eq!(entries[0].level, acacia_editor::state::ConsoleLevel::Info);
    assert!(
        entries[0].message.contains("first editor import"),
        "{}",
        entries[0].message
    );
    assert!(
        !entries[0].message.contains("authored renderer failed"),
        "{}",
        entries[0].message
    );
}

#[test]
fn broken_authored_renderer_still_reports_console_error() {
    crate::initialize_editor_registry();
    let mut session = EditorSession::from_state(acacia_editor::state::EditorState::default());
    let mut views = crate::world_view::WorldViews {
        viewport: Box::new(crate::test_support::world_view::TestWorldView::new(1, 1)),
        asset_preview: Box::new(crate::test_support::world_view::TestWorldView::new(1, 1)),
        game_view: Box::new(crate::test_support::world_view::TestWorldView::new(1, 1)),
        thumbnails: Box::new(crate::test_support::world_view::TestWorldView::new(1, 1)),
    };

    renderers::apply_compiled_world_view_renderer(
        &mut session,
        &mut views,
        Err(crate::world_view::WorldViewError::renderer(std::io::Error::other(
            "invalid render_pipeline settings",
        ))),
    );

    let entries = session.snapshot().console_entries;
    assert_eq!(entries.len(), 1, "{entries:?}");
    assert_eq!(entries[0].level, acacia_editor::state::ConsoleLevel::Error);
    assert!(
        entries[0]
            .message
            .contains("authored renderer failed: invalid render_pipeline settings"),
        "{}",
        entries[0].message
    );
}
