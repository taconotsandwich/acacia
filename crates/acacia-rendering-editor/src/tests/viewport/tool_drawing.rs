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

#[test]
fn screen_disc_and_extension_gizmo_points_paint_all_quadrants_and_rows() {
    use super::super::drawing::OverlayMarks;
    use acacia_editor_host::viewport_contract::GizmoPoint;
    use acacia_editor_protocol::viewport::ToolShape;

    let mut renderer = ViewportRenderer::new_without_gpu(64, 64);
    install_test_view_3d(&mut renderer, None, 0);
    renderer.resize_display(64, 64, 2.0);
    let [cx, cy] = renderer.screen_point([0.0, 0.0, 0.0]).unwrap();
    let centre = renderer.gizmo_camera_view().world_to_screen(Vec3::ZERO).unwrap().to_array();

    renderer.set_tool_shapes(vec![ToolShape::ScreenDisc {
        at: [0.0, 0.0, 0.0],
        pixels: 12.0,
        color: [0.0, 1.0, 0.0, 0.5],
    }]);
    let mut marks = OverlayMarks::new(64, 64);
    renderer.draw_tool_shapes(&mut marks);
    let mut expected_marks = OverlayMarks::new(64, 64);
    let radius = 12.0_f32 * 2.0 * 0.5;
    let segments = 24_usize;
    let disc_color = [0, 255, 0, 128];
    for index in 0..(segments / 2) {
        let angle0 = index as f32 / segments as f32 * std::f32::consts::TAU;
        let angle1 = (index + 1) as f32 / segments as f32 * std::f32::consts::TAU;
        let a = [radius * angle0.cos(), radius * angle0.sin()];
        let b = [radius * angle1.cos(), radius * angle1.sin()];
        expected_marks.triangle(
            [
                centre,
                [centre[0] + a[0], centre[1] + a[1]],
                [centre[0] + b[0], centre[1] + b[1]],
            ],
            disc_color,
        );
        expected_marks.triangle(
            [
                centre,
                [centre[0] - a[0], centre[1] - a[1]],
                [centre[0] - b[0], centre[1] - b[1]],
            ],
            disc_color,
        );
    }
    assert_eq!(marks, expected_marks);

    let mut disc_pixels = vec![0_u8; 64 * 64 * 4];
    marks.paint(&mut disc_pixels, None);
    let quadrants = [(cx - 4, cy - 4), (cx + 4, cy - 4), (cx - 4, cy + 4), (cx + 4, cy + 4)];
    for (qx, qy) in quadrants {
        let idx = ((qy as usize) * 64 + (qx as usize)) * 4;
        let alpha = disc_pixels[idx + 3];
        assert!(
            disc_pixels[idx + 1] > 0 && alpha > 100 && alpha < 160,
            "expected single-pass ScreenDisc pixel at ({qx}, {qy}) around ({cx}, {cy}), got {:?}",
            &disc_pixels[idx..idx + 4]
        );
    }
    for x in (cx - 15)..=(cx + 15) {
        let idx = (((cy - 15) as usize) * 64 + (x as usize)) * 4;
        assert_eq!(
            &disc_pixels[idx..idx + 4],
            &[0, 0, 0, 0],
            "expected no ScreenDisc overdraw above radius at ({x}, {})",
            cy - 15
        );
    }
    for y in (cy - 15)..=(cy + 15) {
        for outside_x in [cx - 15, cx + 15] {
            let idx = ((y as usize) * 64 + (outside_x as usize)) * 4;
            assert_eq!(
                &disc_pixels[idx..idx + 4],
                &[0, 0, 0, 0],
                "expected no ScreenDisc overdraw beyond x radius at ({outside_x}, {y})"
            );
        }
    }

    renderer.set_extension_gizmos(
        Vec::new(),
        vec![GizmoPoint {
            position: [0.0, 0.0, 0.0],
            rgba: [0, 0, 255, 255],
        }],
    );
    let mut gizmo_marks = OverlayMarks::new(64, 64);
    renderer.draw_extension_gizmos(&mut gizmo_marks);
    // A point is `SCRIPT_GIZMO_POINT_SIZE_PX` logical pixels square: 14
    // screen pixels at this view's scale factor of two.
    let half = acacia_editor_theme::viewport::SCRIPT_GIZMO_POINT_SIZE_PX;
    let (px, py) = (cx as f32 + 0.5, cy as f32 + 0.5);
    let [left, top, right, bottom] = [px - half, py - half, px + half, py + half];
    let mut expected_gizmo_marks = OverlayMarks::new(64, 64);
    expected_gizmo_marks.triangle([[left, top], [right, top], [right, bottom]], [0, 0, 255, 255]);
    expected_gizmo_marks.triangle([[left, top], [right, bottom], [left, bottom]], [0, 0, 255, 255]);
    assert_eq!(gizmo_marks, expected_gizmo_marks);

    let mut gizmo_pixels = vec![0_u8; 64 * 64 * 4];
    gizmo_marks.paint(&mut gizmo_pixels, None);
    for row in 0..64_i32 {
        for col in 0..64_i32 {
            let idx = ((row as usize) * 64 + (col as usize)) * 4;
            let inside = ((cx - 7)..=(cx + 6)).contains(&col) && ((cy - 7)..=(cy + 6)).contains(&row);
            let expected = if inside { [0, 0, 255, 255] } else { [0, 0, 0, 0] };
            assert_eq!(
                &gizmo_pixels[idx..idx + 4],
                &expected,
                "unexpected gizmo point pixel at ({col}, {row})"
            );
        }
    }
}

#[test]
fn wire_box_overlay_paints_red_wireframe_pixels() {
    use super::super::drawing::OverlayMarks;
    use acacia_editor_protocol::viewport::ToolShape;

    let mut renderer = ViewportRenderer::new_without_gpu(64, 64);
    install_test_view_3d(&mut renderer, None, 0);
    renderer.set_tool_shapes(vec![ToolShape::WireBox {
        center: [0.0, 0.0, 0.0],
        rotation: None,
        size: [1.0, 1.0, 1.0],
        color: [1.0, 0.0, 0.0, 1.0],
        overlay: true,
    }]);
    let mut marks = OverlayMarks::new(64, 64);
    renderer.draw_tool_shapes(&mut marks);
    assert!(!marks.is_empty());
    let mut pixels = vec![0_u8; 64 * 64 * 4];
    marks.paint(&mut pixels, None);
    assert!(
        pixels.as_chunks::<4>().0.contains(&[255, 0, 0, 255]),
        "expected red wireframe overlay pixels"
    );
}

#[test]
fn viewport_without_view_3d_projects_with_editor_camera_and_rejects_behind_near_plane() {
    let renderer = ViewportRenderer::new_without_gpu(64, 64);
    let tool_view = renderer.tool_view();
    assert_ne!(
        tool_view.view_projection,
        glam::Mat4::IDENTITY.to_cols_array(),
        "tool_view must use the editor camera instead of identity when view_3d is absent"
    );

    let (origin, direction) = renderer.ray_at(32.0, 32.0);
    let eye = renderer.editor_camera.eye();
    let forward = (renderer.editor_camera.target() - eye).normalize();
    assert!(
        Vec3::from_array(origin).distance(eye + forward * super::super::camera::EDITOR_CAMERA_NEAR) < 1e-3,
        "ray origin {origin:?} must start on the editor camera near plane"
    );
    assert!(
        Vec3::from_array(direction).dot(forward) > 0.999,
        "center ray direction {direction:?} must point along the editor camera forward {forward:?}"
    );

    let just_behind_near = eye + forward * (super::super::camera::EDITOR_CAMERA_NEAR * 0.5);
    assert_eq!(
        renderer.screen_point(just_behind_near.to_array()),
        None,
        "points between the eye and DirectX near plane must be rejected"
    );

    let mut renderer_3d = ViewportRenderer::new_without_gpu(64, 64);
    install_test_view_3d(&mut renderer_3d, None, 0);
    let eye_3d = renderer_3d.editor_camera.eye();
    let forward_3d = (renderer_3d.editor_camera.target() - eye_3d).normalize();
    let behind_near_3d = eye_3d + forward_3d * (super::super::camera::EDITOR_CAMERA_NEAR * 0.5);
    assert_eq!(
        renderer_3d.screen_point(behind_near_3d.to_array()),
        None,
        "3D view must reject points behind the DirectX near plane"
    );
}
