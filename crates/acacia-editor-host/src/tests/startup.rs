use super::*;

#[test]
fn recovery_has_no_project_declarations_or_project_worker() {
    let temp = tempfile::tempdir().unwrap();
    let missing = temp.path().join("missing");
    let mut prepared = prepare_editor(&missing, false, None).unwrap();
    assert!(prepared.failure.as_ref().unwrap().contains("missing"));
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
    assert!(prepare_editor(&temp.path().join("missing"), true, None).is_err());
}

#[test]
fn malformed_project_recovers_without_loading_its_extensions() {
    let project = tempfile::tempdir().unwrap();
    std::fs::write(project.path().join("acacia.toml"), "invalid [").unwrap();
    let prepared = prepare_editor(project.path(), false, None).unwrap();
    assert!(prepared.failure.is_some());
    assert!(prepared.session.project_path().is_empty());
}

/// The startup project goes into the recents file of the user's folders
/// the editor is handed, and without them the session keeps no recents.
#[test]
fn startup_registers_its_project_only_in_the_recents_it_is_given() {
    let state = tempfile::tempdir().unwrap();
    let paths = acacia_paths::AcaciaPaths::from_root(state.path());
    let project = tempfile::tempdir().unwrap();
    write_render_project(
        project.path(),
        "\"acacia-rendering2d\", \"acacia-rendering3d\"",
    );
    let root = project.path().canonicalize().unwrap();

    let without = prepare_editor(project.path(), true, None).unwrap();
    assert!(without.session.recent_projects().is_empty());
    assert!(!paths.editor_recents_file().exists());

    let with = prepare_editor(project.path(), true, Some(&paths)).unwrap();
    let recents = with.session.recent_projects();
    assert_eq!(recents.len(), 1, "{recents:?}");
    assert_eq!(Path::new(&recents[0].path), root);
    assert!(paths.editor_recents_file().is_file());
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
    std::fs::write(plugin.join("src/lib.rs"), "").unwrap();
    std::fs::write(script_api.join("src/lib.rs"), "").unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = \"rebuildable\"\n[engine]\nversion = \"0.1.0\"\n[engine.packages]\nenabled = []\n[native_plugins]\nfixture = { path = \"plugin\", importers = false }\n",
    ).unwrap();
    std::fs::write(
        plugin.join("Cargo.toml"),
        "[package]\nname = \"fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n[dependencies]\nacacia-script-rs = { path = \"script-api\" }\n",
    ).unwrap();
    std::fs::write(
        script_api.join("Cargo.toml"),
        "[package]\nname = \"acacia-script-rs\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    acacia_project::cargo_workspace::write_default(project.path(), &["plugin"]).unwrap();
    let images = acacia_project::native_plugins::play_image::image_root(project.path());
    std::fs::create_dir_all(&images).unwrap();
    std::fs::write(images.join("current.json"), "invalid cached publication").unwrap();

    let prepared = prepare_editor(project.path(), false, None).unwrap();
    assert!(prepared.failure.is_none());
    assert_eq!(
        Path::new(prepared.session.project_path()),
        project.path().canonicalize().unwrap()
    );
    let services = services_for_session(prepared.session);
    services.initialize_extensions(false).unwrap();
    assert!(services.managed_editor().borrow().windows.is_empty());
    assert!(
        services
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
            })
    );
    services.shutdown_with_host();
    let services =
        services_for_session(prepare_editor(project.path(), true, None).unwrap().session);
    assert!(services.initialize_extensions(true).is_err());
}

/// Live services for `session` on renderers that open no GPU device, for tests
/// that never draw. On a software rasterizer each renderer that opens one
/// compiles its whole pipeline set, about 1 GB and 10 s apiece.
pub(crate) fn services_for_session(
    session: EditorSession,
) -> std::rc::Rc<crate::editor_services::EditorServices> {
    use crate::{
        editor_services::{EditorServiceInputs, EditorServices},
        render_coordinator::VisibleRenderers,
        viewport_contract::ViewportRenderer,
    };
    let renderer = || ViewportRenderer::new_without_gpu(1, 1);
    let (_, logs) = acacia_console::LogCollector::channel();
    std::rc::Rc::new(
        EditorServices::new(EditorServiceInputs {
            session: std::rc::Rc::new(std::cell::RefCell::new(session)),
            managed_editor: Default::default(),
            dock: acacia_editor::dock::controller::DockState::new(),
            renderers: VisibleRenderers {
                viewport: renderer(),
                asset_preview: renderer(),
                game_view: renderer(),
            },
            thumbnail_renderer: renderer(),
            logs,
        })
        .unwrap()
        .with_linked_editors(std::rc::Rc::new(
            acacia_editor_rs::LinkedEditorSession::default(),
        )),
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
    open_render_project_into(
        project,
        paths,
        crate::viewport_contract::ViewportRenderer::new(64, 64),
    )
}

fn open_render_project_into(
    project: &Path,
    paths: &acacia_paths::AcaciaPaths,
    viewport: crate::viewport_contract::ViewportRenderer,
) -> (EditorSession, crate::render_coordinator::VisibleRenderers) {
    use crate::{render_coordinator::VisibleRenderers, viewport_contract::ViewportRenderer};
    let prepared = prepare_editor(project, false, None).unwrap();
    assert!(prepared.failure.is_none(), "{:?}", prepared.failure);
    let mut session = prepared.session;
    let mut visible = VisibleRenderers {
        viewport,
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
    for (text, detail) in [
        (
            format!("schema = {}\nmode = \"3d\"\n", i64::MAX),
            format!("unsupported version {}; expected 1", i64::MAX),
        ),
        (
            "mode = \"3d\"\n".to_string(),
            "version is missing".to_string(),
        ),
    ] {
        std::fs::write(&saved, text).unwrap();
        let error = crate::scene_view_mode::load(&paths, &root).unwrap_err();
        assert_eq!(
            error.to_string(),
            format!("scene view state {}: {detail}", saved.display())
        );
    }
}

/// The rendering path an authored renderer names for the forward path.
#[cfg(feature = "editor-package-acacia-rendering3d")]
const FORWARD: i64 = 0;
/// The rendering path an authored renderer names for the deferred path, the
/// one the editor's 3D pipeline is built in.
#[cfg(feature = "editor-package-acacia-rendering3d")]
const DEFERRED: i64 = 2;

/// Author a Camera3D renderer on the rendering path `path` whose features
/// are a colour grading at `post_exposure` stops and a tonemap, and select
/// it as the project's default Camera3D renderer.
#[cfg(feature = "editor-package-acacia-rendering3d")]
fn write_graded_renderer(root: &Path, path: i64, post_exposure: f32) {
    const RENDERER: &str = "6c0f4f0e-5d0a-4a43-9a51-2b1f3c7d8e01";
    const TONEMAP: &str = "8e2d6a3b-1c4f-4b7e-a0d9-5f6e7a8b9c02";
    const GRADING: &str = "3f7b9c1d-2e4a-4c6b-8d0f-1a2b3c4d5e03";
    let entry = |id: &str, path: &str, type_name: &str| {
        format!(
            "\n[[assets]]\nid = \"{id}\"\npath = \"{path}\"\nkey = \"project://{path}\"\ntype_name = \"{type_name}\"\n\n[assets.importer]\nimporter_id = \"acaciadata\"\n\n[assets.importer.settings]\n"
        )
    };
    let registry = acacia_asset::AssetRegistry::from_toml(&format!(
        "schema = 1\n{}{}{}",
        entry(
            RENDERER,
            "assets/rendering/renderer.acaciadata",
            "AcaciaRendererAsset3D"
        ),
        entry(
            TONEMAP,
            "assets/rendering/tonemap.acaciadata",
            "AcaciaTonemapFeature"
        ),
        entry(
            GRADING,
            "assets/rendering/grading.acaciadata",
            "AcaciaColorGradingFeature"
        ),
    ))
    .unwrap();
    let mut writer = acacia_asset::ProjectImportStore::begin_write(root).unwrap();
    *writer.registry_mut() = registry;
    writer.commit().unwrap();
    let write = |relative: &str, contents: String| {
        let path = root.join(relative);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, contents).unwrap();
    };
    write(
        "assets/rendering/tonemap.acaciadata",
        "type = \"AcaciaTonemapFeature\"\norder = 10\n".to_string(),
    );
    write(
        "assets/rendering/grading.acaciadata",
        format!(
            "type = \"AcaciaColorGradingFeature\"\norder = 5\npost_exposure = {post_exposure:?}\n"
        ),
    );
    write(
        "assets/rendering/renderer.acaciadata",
        format!(
            "type = \"AcaciaRendererAsset3D\"\nrendering_path = {path}\nfeature_assets = [\"{GRADING}\", \"{TONEMAP}\"]\n"
        ),
    );
    write(
        "settings/project/render_pipeline.acaciadata",
        format!(
            "type = \"AcaciaRenderPipelineAsset\"\ndefault_camera3d_renderer = \"{RENDERER}\"\n"
        ),
    );
}

/// Whether the pipeline `renderer` draws with has the feature `id` on.
#[cfg(feature = "editor-package-acacia-rendering3d")]
fn feature_on(renderer: &crate::viewport_contract::ViewportRenderer, id: &str) -> bool {
    renderer
        .app
        .world
        .resource::<acacia_render::RenderPipeline>()
        .feature_info()
        .iter()
        .any(|feature| feature.id == id && feature.enabled)
}

/// The scene view draws with the renderer the project authors, as the Game
/// View and players do. Both views shape their pipeline for the rendering
/// path the renderer names, deferred or forward, and draw a frame with it,
/// and a renderer that grades the image three stops brighter brightens the
/// scene view on either path.
#[cfg(feature = "editor-package-acacia-rendering3d")]
#[test]
fn the_scene_view_draws_with_the_authored_renderer() {
    use crate::viewport_contract::ViewportRenderer;
    use acacia_editor::viewport::ViewportSurfaceKind;
    let Some(gpu) = crate::viewport_world::shared_test_gpu() else {
        return;
    };
    let state = tempfile::tempdir().unwrap();
    let paths = acacia_paths::AcaciaPaths::from_root(state.path());
    // The mean brightness of the scene view of a project that authors a
    // renderer on a rendering path with a graded post exposure, or none.
    let brightness = |renderer: Option<(i64, f32)>| {
        let project = tempfile::tempdir().unwrap();
        write_render_project(project.path(), "\"acacia-rendering3d\"");
        if let Some((path, post_exposure)) = renderer {
            write_graded_renderer(project.path(), path, post_exposure);
        }
        let (session, mut renderers) = open_render_project_into(
            project.path(),
            &paths,
            ViewportRenderer::new_with_gpu(64, 64, gpu.clone()),
        );
        let failures = session
            .snapshot()
            .console_entries
            .iter()
            .filter(|entry| entry.message.contains("authored renderer"))
            .map(|entry| entry.message.clone())
            .collect::<Vec<_>>();
        assert!(failures.is_empty(), "{failures:?}");
        // Without a renderer, both views keep the editor's deferred pipeline.
        let path = renderer.map_or(DEFERRED, |(path, _)| path);
        for (view, name) in [
            (&renderers.viewport, "scene view"),
            (&renderers.game_view, "Game View"),
        ] {
            assert_eq!(
                feature_on(view, "acacia::gbuffer"),
                path == DEFERRED,
                "the {name}'s G-buffer on path {path}"
            );
            assert!(
                feature_on(view, "acacia::tonemap"),
                "the {name}'s tonemap on path {path}"
            );
        }
        renderers
            .game_view
            .capture_frame(
                ViewportSurfaceKind::RuntimeGameView,
                crate::render_coordinator::TEST_CAPTURE_TIMEOUT,
            )
            .unwrap_or_else(|error| panic!("the Game View draws on path {path}: {error}"));
        let pixels = renderers
            .viewport
            .capture_frame(
                ViewportSurfaceKind::EditorWorld,
                crate::render_coordinator::TEST_CAPTURE_TIMEOUT,
            )
            .unwrap();
        let (pixels, _) = pixels.as_chunks::<4>();
        let sum: f64 = pixels
            .iter()
            .map(|pixel| {
                pixel[..3]
                    .iter()
                    .map(|&channel| f64::from(channel))
                    .sum::<f64>()
            })
            .sum();
        sum / (3.0 * pixels.len() as f64)
    };
    let built_in = brightness(None);
    for path in [DEFERRED, FORWARD] {
        let authored = brightness(Some((path, 3.0)));
        assert!(
            authored > built_in + 40.0,
            "the scene view applies the authored post exposure on path {path}: \
             built-in mean {built_in:.1}, authored mean {authored:.1}"
        );
    }
}

#[cfg(feature = "editor-package-acacia-rendering3d")]
#[test]
fn four_renderer_startup_reaches_first_frame() {
    use crate::{render_coordinator::VisibleRenderers, viewport_contract::ViewportRenderer};
    use acacia_editor::viewport::ViewportSurfaceKind;
    let started = std::time::Instant::now();
    let Some(gpu) = crate::viewport_world::shared_test_gpu() else {
        return;
    };
    let gpu = gpu.with_pipeline_waiting(false);
    let state = tempfile::tempdir().unwrap();
    let paths = acacia_paths::AcaciaPaths::from_root(state.path());
    let project = tempfile::tempdir().unwrap();
    write_render_project(project.path(), "\"acacia-rendering3d\"");
    let prepared = prepare_editor(project.path(), true, None).unwrap();
    assert!(prepared.failure.is_none());
    let mut session = prepared.session;
    let mut visible = VisibleRenderers {
        viewport: ViewportRenderer::new_with_gpu(64, 64, gpu.clone()),
        asset_preview: ViewportRenderer::new_with_gpu(1, 1, gpu.clone()),
        game_view: ViewportRenderer::new_with_gpu(1, 1, gpu.clone()),
    };
    let mut thumbnails = ViewportRenderer::new_with_gpu(1, 1, gpu);
    renderers::initialize_renderers(&mut session, &mut visible, &mut thumbnails, Some(&paths));
    let initialized = started.elapsed().as_secs_f64();
    let pixels = visible
        .viewport
        .capture_frame(
            ViewportSurfaceKind::EditorWorld,
            crate::render_coordinator::TEST_CAPTURE_TIMEOUT,
        )
        .expect("the initialized scene viewport reaches its first frame");
    assert!(!pixels.is_empty());
    println!(
        "pipeline_editor_metrics={{\"initialize_seconds\":{initialized},\"first_frame_seconds\":{}}}",
        started.elapsed().as_secs_f64()
    );
}
