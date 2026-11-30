use acacia_editor::session::EditorSession;
use acacia_editor_host::startup::{prepare_editor, renderers};
use acacia_editor_host::world_view::{WorldView, WorldViews};
use acacia_editor_test_support::projects::write_render_project;
use acacia_rendering_editor::viewport::ViewportRenderer;
use std::path::Path;

#[cfg(feature = "acacia-rendering3d")]
const FORWARD: i64 = 0;
#[cfg(feature = "acacia-rendering3d")]
const DEFERRED: i64 = 2;

fn open_render_project_into(
    project: &Path,
    paths: &acacia_paths::AcaciaPaths,
    viewport: ViewportRenderer,
) -> (EditorSession, WorldViews) {
    let prepared = prepare_editor(project, false, None).unwrap();
    assert!(prepared.failure.is_none(), "{:?}", prepared.failure);
    let mut session = prepared.session;
    let mut visible = acacia_rendering_editor::startup::Renderers {
        viewport,
        asset_preview: ViewportRenderer::new(1, 1),
        game_view: ViewportRenderer::new(1, 1),
        thumbnails: ViewportRenderer::new(1, 1),
    }
    .into_world_views();
    renderers::initialize_renderers(&mut session, &mut visible, Some(paths));
    (session, visible)
}

/// Author a Camera3D renderer on the rendering path `path` whose features
/// are a colour grading at `post_exposure` stops and a tonemap, and select
/// it as the project's default Camera3D renderer.
#[cfg(feature = "acacia-rendering3d")]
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
#[cfg(feature = "acacia-rendering3d")]
fn feature_on(renderer: &dyn WorldView, id: &str) -> bool {
    renderer
        .world()
        .expect("the rendering World View keeps a world")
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
#[cfg(feature = "acacia-rendering3d")]
#[test]
fn the_scene_view_draws_with_the_authored_renderer() {
    crate::initialize_editor_registry();
    use acacia_editor::viewport::ViewportSurfaceKind;
    use acacia_rendering_editor::viewport::ViewportRenderer;
    let Some(gpu) = acacia_rendering_editor::viewport_world::shared_test_gpu() else {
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
                feature_on(&**view, "acacia::gbuffer"),
                path == DEFERRED,
                "the {name}'s G-buffer on path {path}"
            );
            assert!(
                feature_on(&**view, "acacia::tonemap"),
                "the {name}'s tonemap on path {path}"
            );
        }
        renderers
            .game_view
            .capture_frame(
                ViewportSurfaceKind::RuntimeGameView,
                acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
            )
            .unwrap_or_else(|error| panic!("the Game View draws on path {path}: {error}"));
        let pixels = renderers
            .viewport
            .capture_frame(
                ViewportSurfaceKind::EditorWorld,
                acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT,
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

#[cfg(feature = "acacia-rendering3d")]
#[test]
fn four_renderer_startup_reaches_first_frame() {
    crate::initialize_editor_registry();
    if acacia_rendering_editor::viewport_world::shared_test_gpu().is_none() {
        return;
    }
    let state = tempfile::tempdir().unwrap();
    let project = tempfile::tempdir().unwrap();
    write_render_project(project.path(), "\"acacia-rendering3d\"");
    let frame = acacia_rendering_editor::startup_workload::reach_first_frame(
        project.path(),
        state.path(),
        |_| {},
    )
    .expect("the initialized scene viewport reaches its first frame");
    assert!(frame.bytes > 0);
}
