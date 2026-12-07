//! A renderer reading an imported cube mesh, and its first ready frame.

#[cfg(feature = "rendering3d-test-support")]
use std::path::Path;

#[cfg(feature = "rendering3d-test-support")]
use super::asset_hydration::record_import_output;
use super::*;

/// A renderer reading `project`'s import store, which holds a cube mesh.
#[cfg(feature = "rendering3d-test-support")]
pub fn renderer_with_cube(mut renderer: ViewportRenderer, project: &Path) -> (ViewportRenderer, AssetId) {
    let mesh = AssetId::new();
    record_import_output(project, mesh, &encode_mesh(&cube_mesh()).unwrap(), "acacia.mesh.mesh");
    renderer
        .set_project_import_store(project.to_path_buf(), acacia_asset::ImportTarget::default())
        .unwrap();
    (renderer, mesh)
}

pub fn render_ready(renderer: &mut ViewportRenderer) -> Vec<u8> {
    let fallback = renderer.render();
    renderer
        .wait_for_pending_readback(acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT)
        .unwrap_or(fallback)
}

#[test]
fn ray_at_and_screen_square_overlay_use_camera_origin_scale_and_full_rgba() {
    use super::super::drawing::OverlayMarks;
    use acacia_editor_protocol::viewport::ToolShape;

    let mut renderer = ViewportRenderer::new_without_gpu(64, 64);
    install_test_view_3d(&mut renderer, None, 0);
    let (origin, dir) = renderer.ray_at(32.0, 32.0);
    assert_ne!(origin, [0.0; 3]);
    assert!((Vec3::from_array(dir).length() - 1.0).abs() < 1e-4);

    renderer.set_tool_shapes(vec![ToolShape::ScreenSquare {
        at: [0.0, 0.0, 0.0],
        pixels: 20.0,
        color: [1.0, 0.0, 0.0, 1.0],
    }]);
    let mut marks = OverlayMarks::new(64, 64);
    renderer.draw_tool_shapes(&mut marks);
    let mut pixels = vec![0_u8; 64 * 64 * 4];
    marks.paint(&mut pixels, None);
    let mut red_xs = pixels
        .as_chunks::<4>()
        .0
        .iter()
        .enumerate()
        .filter(|(_, px)| px[0] == 255 && px[1] == 0 && px[3] == 255)
        .map(|(index, _)| index % 64)
        .collect::<Vec<_>>();
    red_xs.sort_unstable();
    assert!(!red_xs.is_empty(), "expected 255 red pixels for ScreenSquare");
    let width = red_xs.last().unwrap() - red_xs.first().unwrap() + 1;
    assert!(width <= 22, "expected ~20px ScreenSquare, got width {width}");
}
