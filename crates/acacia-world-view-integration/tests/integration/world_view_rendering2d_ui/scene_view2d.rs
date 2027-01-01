use acacia_core::{AssetId, Vector2};
use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_editor_host::viewport_contract::ViewportViewMode;
use acacia_editor_test_support::ui_fixtures::screen_camera_canvas;
use acacia_editor_test_support::world_view::{node_2d, test_world};
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::test_support::canvas_picking::active_runtime_camera2d;
use acacia_rendering_editor::viewport::test_support::import_catalog::publish;
use acacia_rendering_editor::viewport::test_support::moves::assert_an_edit_draws_as_a_reload;
use acacia_rendering_editor::viewport::test_support::scene_view2d::capture_scene;
use acacia_rendering_editor::viewport::test_support::scene_view2d::no_post_scene;
use acacia_rendering_editor::viewport::test_support::scene_view2d::scene_pixel;
use acacia_rendering_editor::viewport::test_support::scene_view2d::write_manifest;
use uuid::Uuid;

#[test]
fn a_no_post_scene_view_draws_camera_ui_from_its_late_kind_renderer() {
    crate::initialize_editor_registry();
    let Some((_project, mut renderer, _)) = no_post_scene() else {
        return;
    };
    let camera = active_runtime_camera2d(&renderer).unwrap().0;
    let canvas = renderer.app.world.spawn();
    let bytes = acacia_editor_test_support::ui_documents::compiled_bytes(
        "<!DOCTYPE html><html style=\"width:100%;height:100%;\">\
         <body style=\"margin:0;width:100%;height:100%;background-color:#ff0000;\"></body></html>",
    );
    let document = renderer
        .app
        .world
        .resource::<acacia_loader::AssetServer>()
        .load_from_bytes::<acacia_node::NodeAsset>(AssetId::new(), &bytes);
    let ui = screen_camera_canvas(document, camera)
        .with_reference_resolution(Vector2::new(64.0, 64.0))
        .with_depth_test(true);
    renderer.app.world.add_component(canvas, ui);
    let pixels = capture_scene(&mut renderer, ViewportSurfaceKind::EditorWorld);
    assert_eq!(
        scene_pixel(&pixels, 32, 32),
        [255, 0, 0, 255],
        "the direct scene view must retain camera UI without scene depth"
    );
}

#[test]
fn a_moved_world_space_canvas_draws_as_a_reload_of_its_world_does() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    write_manifest(project.path(), &["acacia-rendering2d", "acacia-ui"]);
    let document = AssetId::new();
    let bytes = acacia_editor_test_support::ui_documents::compiled_bytes(
        "<!DOCTYPE html><html style=\"width:100%;height:100%;\">\
         <body style=\"margin:0;width:100%;height:100%;background-color:#ff0000;\"></body></html>",
    );
    publish::<acacia_node::NodeAsset>(project.path(), document, &bytes);
    let mut canvas = node_2d(Uuid::new_v4(), [0.0, 0.0]);
    let fields = format!(
        "Document = \"{document}\"\nRenderMode = \"WorldSpace\"\nWorldPlacement = \"{}\"\n\
         ReferenceResolution = [64.0, 64.0]\nWorldSize = [1.0, 1.0]\nDepthTest = false",
        canvas.id
    );
    canvas
        .components
        .insert("UICanvas".into(), toml::from_str(&fields).unwrap());
    let before = test_world(vec![canvas]);
    let mut moved = before.clone();
    moved.nodes[0].transform_2d.as_mut().unwrap().position = [0.4, 0.3];
    let view = || {
        let mut view = ViewportRenderer::new(64, 64);
        acacia_editor_host::viewport_startup::configure_viewport_project_assets(&mut view, project.path()).unwrap();
        view.set_view_mode(ViewportViewMode::D2);
        view
    };
    assert_an_edit_draws_as_a_reload(view, &before, &moved, ViewportSurfaceKind::EditorWorld, |_| {});
}
