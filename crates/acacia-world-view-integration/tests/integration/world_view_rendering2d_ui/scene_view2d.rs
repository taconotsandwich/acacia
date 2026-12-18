use acacia_core::AssetId;
use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_editor_test_support::ui_fixtures::screen_camera_canvas;
use acacia_rendering_editor::viewport::test_support::canvas_picking::active_runtime_camera2d;
use acacia_rendering_editor::viewport::test_support::scene_view2d::capture_scene;
use acacia_rendering_editor::viewport::test_support::scene_view2d::no_post_scene;
use acacia_rendering_editor::viewport::test_support::scene_view2d::scene_pixel;

#[test]
fn a_no_post_scene_view_draws_camera_ui_from_its_late_kind_pipeline() {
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
        .load_from_bytes::<acacia_ui_core::CompiledUIDocument>(AssetId::new(), &bytes);
    let mut ui = screen_camera_canvas(document, camera);
    ui.reference_resolution = [64.0, 64.0];
    ui.depth_test = true;
    renderer.app.world.add_component(canvas, ui);
    let pixels = capture_scene(&mut renderer, ViewportSurfaceKind::EditorWorld);
    assert_eq!(
        scene_pixel(&pixels, 32, 32),
        [255, 0, 0, 255],
        "the direct scene view must retain camera UI without scene depth"
    );
}
