//! A renderer reading an imported cube mesh, and its first ready frame.

#[cfg(feature = "rendering3d-test-support")]
use std::path::Path;

#[cfg(feature = "rendering3d-test-support")]
use super::asset_hydration::record_import_output;
use super::*;
#[cfg(test)]
use acacia_core::Vector2;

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
fn screen_disc_paints_all_quadrants_and_rows() {
    use super::super::drawing::OverlayMarks;
    use acacia_editor_protocol::viewport::ToolShape;

    let mut renderer = ViewportRenderer::new_without_gpu(64, 64);
    install_test_view_3d(&mut renderer, None, 0);
    renderer.resize_display(64, 64, 2.0);
    let [cx, cy] = renderer.screen_point([0.0, 0.0, 0.0]).unwrap();
    let centre = renderer
        .gizmo_camera_view()
        .world_to_screen(Vec3::ZERO)
        .unwrap()
        .to_array();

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
        depth_mode: acacia_editor_protocol::viewport::GizmoDepthMode::Overlay,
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

#[cfg(test)]
fn collect_gizmo_batch(renderer: &mut ViewportRenderer) -> acacia_gizmos::GizmoPrimitiveBatch {
    let mut batch = acacia_gizmos::GizmoPrimitiveBatch::default();
    let config = acacia_gizmos::GizmoConfigStore::default();
    if let Some(gizmos) = renderer.app.world.get_resource::<acacia_gizmos::Gizmos3D>() {
        acacia_gizmos::engine::collect_gizmos_3d(&gizmos, &config, &mut batch);
    }
    batch
}

#[cfg(test)]
fn replay_one_gizmo_shape(
    scale_factor: f64,
    shape: acacia_editor_protocol::viewport::GizmoShape,
) -> acacia_gizmos::GizmoPrimitiveBatch {
    let mut renderer = ViewportRenderer::new_without_gpu(64, 64);
    renderer.app.add_plugin(acacia_gizmos::GizmosPlugin);
    renderer.resize_display(64, 64, scale_factor);
    renderer.set_extension_gizmos(vec![shape]);
    renderer.queue_extension_gizmos();
    collect_gizmo_batch(&mut renderer)
}

#[test]
fn extension_gizmos_queue_depth_tested_solids_markers_and_shapes_with_acacia_gizmos() {
    use acacia_core::Color;
    use acacia_editor_protocol::viewport::GizmoShape;
    use acacia_editor_theme::viewport::{SCRIPT_GIZMO_POINT_SIZE_PX, ViewportPalette, rgba_f32};
    use acacia_gizmos::{GizmoMarkerShape, unpack_depth_mode_tag};

    let red = [1.0, 0.0, 0.0, 1.0];

    let disc = replay_one_gizmo_shape(
        1.0,
        GizmoShape::WireDisc {
            center: [1.0, 2.0, 3.0],
            normal: [0.0, 0.0, 2.0],
            radius: 0.5,
            color: red,
        },
    );
    assert!(!disc.segments.is_empty());
    for seg in &disc.segments {
        assert_eq!(unpack_depth_mode_tag(seg.style_flags), 0, "gizmos must be depth-tested");
        let a = Vec3::new(seg.a[0], seg.a[1], seg.a[2]);
        let b = Vec3::new(seg.b[0], seg.b[1], seg.b[2]);
        assert!((a.z - 3.0).abs() < 1e-4 && (b.z - 3.0).abs() < 1e-4);
        assert!((a.distance(Vec3::new(1.0, 2.0, 3.0)) - 0.5).abs() < 1e-4);
    }

    let rect = replay_one_gizmo_shape(
        1.0,
        GizmoShape::WireRect {
            center: [0.0; 3],
            rotation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2).to_array(),
            size: [2.0, 1.0],
            color: red,
        },
    );
    assert_eq!(rect.segments.len(), 4);
    for seg in &rect.segments {
        assert_eq!(unpack_depth_mode_tag(seg.style_flags), 0);
        assert!(seg.a[0].abs() < 1e-4 && (seg.a[2].abs() - 1.0).abs() < 1e-4 && (seg.a[1].abs() - 0.5).abs() < 1e-4);
    }

    let turned = replay_one_gizmo_shape(
        1.0,
        GizmoShape::WireBox {
            center: [0.0; 3],
            rotation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_4).to_array(),
            size: [2.0, 2.0, 2.0],
            color: red,
        },
    );
    assert_eq!(turned.segments.len(), 12);
    for seg in &turned.segments {
        assert!((seg.a[1].abs() - 1.0).abs() < 1e-4);
        assert!(seg.a[0].abs() < 1e-4 || seg.a[2].abs() < 1e-4);
    }

    let cube = replay_one_gizmo_shape(
        1.0,
        GizmoShape::WireCube {
            center: [0.0; 3],
            size: [2.0, 2.0, 2.0],
            color: red,
        },
    );
    assert_eq!(cube.segments.len(), 12);

    let solid_box = replay_one_gizmo_shape(
        1.0,
        GizmoShape::Box {
            center: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            size: [2.0, 2.0, 2.0],
            color: red,
        },
    );
    assert_eq!(solid_box.triangles.len(), 12, "Box must be filled with 12 triangles");
    assert!(solid_box.segments.is_empty());
    assert_eq!(unpack_depth_mode_tag(solid_box.triangles[0].style_flags), 0);

    let solid_sphere = replay_one_gizmo_shape(
        1.0,
        GizmoShape::Sphere {
            center: [0.0; 3],
            radius: 1.0,
            color: red,
        },
    );
    assert!(
        !solid_sphere.triangles.is_empty(),
        "Sphere must be filled with triangles"
    );
    assert!(solid_sphere.segments.is_empty());
    assert_eq!(unpack_depth_mode_tag(solid_sphere.triangles[0].style_flags), 0);

    let point = replay_one_gizmo_shape(
        2.0,
        GizmoShape::Point {
            position: [1.0, 2.0, 3.0],
            color: red,
        },
    );
    assert!(point.segments.is_empty());
    assert_eq!(point.markers.len(), 1);
    assert_eq!(point.markers[0].shape, GizmoMarkerShape::Square as u32);
    assert_eq!(point.markers[0].pos_size[3], SCRIPT_GIZMO_POINT_SIZE_PX * 2.0);
    assert_eq!(unpack_depth_mode_tag(point.markers[0].style_flags), 0);

    for shape in acacia_editor_protocol::viewport::GizmoMarkerShape::ALL {
        let expected_shape = match shape {
            acacia_editor_protocol::viewport::GizmoMarkerShape::Dot => GizmoMarkerShape::Dot,
            acacia_editor_protocol::viewport::GizmoMarkerShape::Ring => GizmoMarkerShape::Ring,
            acacia_editor_protocol::viewport::GizmoMarkerShape::Diamond => GizmoMarkerShape::Diamond,
            acacia_editor_protocol::viewport::GizmoMarkerShape::Cross => GizmoMarkerShape::Cross,
            acacia_editor_protocol::viewport::GizmoMarkerShape::Square => GizmoMarkerShape::Square,
            acacia_editor_protocol::viewport::GizmoMarkerShape::SquareOutline => GizmoMarkerShape::SquareOutline,
        };
        let batch = replay_one_gizmo_shape(
            1.5,
            GizmoShape::Marker {
                position: [0.0; 3],
                size_px: 10.0,
                shape,
                color: red,
            },
        );
        assert_eq!(batch.markers.len(), 1, "marker {shape:?}");
        assert_eq!(batch.markers[0].shape, expected_shape as u32, "marker {shape:?}");
        assert!((batch.markers[0].pos_size[3] - 15.0).abs() < 1e-4, "marker {shape:?}");
        assert_eq!(unpack_depth_mode_tag(batch.markers[0].style_flags), 0);
    }

    let axes = replay_one_gizmo_shape(
        1.0,
        GizmoShape::Axes {
            origin: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            length: 1.5,
        },
    );
    assert_eq!(axes.segments.len(), 15, "3 arrows with 4 head prongs each");
    let expected_axis_colors = ViewportPalette::from_theme().axes().map(|token| {
        let [r, g, b, a] = rgba_f32(token);
        Color::new(r, g, b, a).to_linear().to_array()
    });
    assert_eq!(axes.segments[0].color, expected_axis_colors[0]);
    assert_eq!(axes.segments[5].color, expected_axis_colors[1]);
    assert_eq!(axes.segments[10].color, expected_axis_colors[2]);

    let cone = replay_one_gizmo_shape(
        1.0,
        GizmoShape::Cone {
            tip: [0.0, 1.0, 0.0],
            direction: [0.0, -1.0, 0.0],
            radius: 0.5,
            height: 2.0,
            color: red,
        },
    );
    assert!(!cone.segments.is_empty());
    let base_pt = Vec3::new(cone.segments[0].a[0], cone.segments[0].a[1], cone.segments[0].a[2]);
    assert!((base_pt.y - (-1.0)).abs() < 1e-4);
    assert!((Vec2::new(base_pt.x, base_pt.z).length() - 0.5).abs() < 1e-4);

    let arc = replay_one_gizmo_shape(
        1.0,
        GizmoShape::Arc {
            center: [0.0; 3],
            normal: [0.0, 1.0, 0.0],
            from_dir: [1.0, 0.0, 0.0],
            radius: 2.0,
            angle: std::f32::consts::FRAC_PI_2,
            color: red,
        },
    );
    assert!(!arc.segments.is_empty());
    for seg in &arc.segments {
        let p = Vec3::new(seg.a[0], seg.a[1], seg.a[2]);
        assert!((p.length() - 2.0).abs() < 1e-4, "unexpected arc radius {p}");
    }

    let arrow = replay_one_gizmo_shape(
        1.0,
        GizmoShape::Arrow {
            from: [0.0; 3],
            to: [0.0, 10.0, 0.0],
            head_size: 2.0,
            color: red,
        },
    );
    assert_eq!(arrow.segments.len(), 5);
    assert!((arrow.segments[1].b[1] - 8.0).abs() < 1e-4);

    let capsule = replay_one_gizmo_shape(
        1.0,
        GizmoShape::Capsule {
            center: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            radius: 0.5,
            height: 2.0,
            color: red,
        },
    );
    assert!(!capsule.segments.is_empty());

    let cylinder = replay_one_gizmo_shape(
        1.0,
        GizmoShape::Cylinder {
            center: [0.0; 3],
            rotation: [0.0, 0.0, 0.0, 1.0],
            radius: 0.5,
            height: 2.0,
            color: red,
        },
    );
    assert!(!cylinder.segments.is_empty());

    let poly = replay_one_gizmo_shape(
        1.0,
        GizmoShape::Polyline {
            points: vec![[0.0; 3], [1.0, 0.0, 0.0], [1.0, 1.0, 0.0]],
            closed: true,
            color: red,
        },
    );
    assert_eq!(poly.segments.len(), 3);

    let cross = replay_one_gizmo_shape(
        1.0,
        GizmoShape::Cross {
            center: [0.0; 3],
            length: 2.0,
            color: red,
        },
    );
    assert_eq!(cross.segments.len(), 3);

    let label = replay_one_gizmo_shape(
        1.0,
        GizmoShape::Label {
            position: [0.0, 1.0, 0.0],
            text: "Origin".into(),
            size_px: None,
            color: red,
        },
    );
    assert!(label.segments.is_empty());
    assert_eq!(label.labels.len(), 1);
    assert_eq!(label.labels[0].text, "Origin");
    assert_eq!(label.labels[0].font_size_px, 12.0);

    let sized = replay_one_gizmo_shape(
        2.0,
        GizmoShape::Label {
            position: [0.0, 1.0, 0.0],
            text: "Origin".into(),
            size_px: Some(20.0),
            color: red,
        },
    );
    assert_eq!(sized.labels[0].font_size_px, 40.0);
}

#[test]
fn non_overlay_tool_shapes_queue_depth_tested_onto_gizmos_3d() {
    use acacia_editor_protocol::viewport::{GizmoDepthMode, ToolShape};
    use acacia_gizmos::unpack_depth_mode_tag;

    let mut renderer = ViewportRenderer::new_without_gpu(64, 64);
    renderer.app.add_plugin(acacia_gizmos::GizmosPlugin);
    let red = [1.0, 0.0, 0.0, 1.0];
    renderer.set_tool_shapes(vec![
        ToolShape::WireBox {
            center: [0.0; 3],
            rotation: Some(Quat::from_rotation_y(std::f32::consts::FRAC_PI_4).to_array()),
            size: [2.0, 2.0, 2.0],
            color: red,
            depth_mode: GizmoDepthMode::DepthTested,
        },
        ToolShape::WireSphere {
            center: [1.0, 0.0, 0.0],
            rotation: Some(Quat::from_rotation_x(std::f32::consts::FRAC_PI_4).to_array()),
            radius: 1.0,
            color: red,
            depth_mode: GizmoDepthMode::DepthTested,
        },
        ToolShape::WireDisc {
            center: [0.0, 1.0, 0.0],
            normal: [0.0, 1.0, 0.0],
            radius: 0.5,
            color: red,
            depth_mode: GizmoDepthMode::DepthTested,
        },
    ]);
    renderer.queue_tool_shapes();
    let batch = collect_gizmo_batch(&mut renderer);
    assert!(!batch.segments.is_empty());
    assert!(
        batch
            .segments
            .iter()
            .all(|seg| unpack_depth_mode_tag(seg.style_flags) == 0),
        "non-overlay tool shapes must be depth-tested"
    );
}

#[test]
fn a_tool_shape_is_hidden_as_its_depth_mode_says() {
    use acacia_editor_protocol::viewport::{GizmoDepthMode, ToolShape};
    use acacia_gizmos::unpack_depth_mode_tag;

    let drawn = |depth_mode| {
        let mut renderer = ViewportRenderer::new_without_gpu(64, 64);
        renderer.app.add_plugin(acacia_gizmos::GizmosPlugin);
        renderer.set_tool_shapes(vec![ToolShape::Line {
            from: [0.0; 3],
            to: [1.0, 0.0, 0.0],
            color: [1.0, 0.0, 0.0, 1.0],
            depth_mode,
        }]);
        renderer.queue_tool_shapes();
        let batch = collect_gizmo_batch(&mut renderer);
        batch
            .segments
            .iter()
            .map(|seg| unpack_depth_mode_tag(seg.style_flags))
            .collect::<Vec<_>>()
    };
    assert_eq!(drawn(GizmoDepthMode::DepthTested), [0]);
    assert_eq!(drawn(GizmoDepthMode::Occluded(0.5)), [1]);
    assert_eq!(drawn(GizmoDepthMode::Overlay), [0_u8; 0], "the overlay pass paints it");
}

#[test]
fn extension_gizmos_skip_queueing_during_frame_override() {
    struct NoopOverride;
    impl acacia_editor_host::world_view::FrameOverride for NoopOverride {
        fn draw(&self, _app: &mut acacia_app::App) -> Result<(), acacia_editor_host::world_view::FrameOverrideError> {
            Ok(())
        }
    }

    let mut renderer = ViewportRenderer::new_without_gpu(64, 64);
    renderer.app.add_plugin(acacia_gizmos::GizmosPlugin);
    renderer.frame_override = Some(Box::new(NoopOverride));
    renderer.set_extension_gizmos(vec![acacia_editor_protocol::viewport::GizmoShape::Line {
        from: [0.0; 3],
        to: [1.0, 0.0, 0.0],
        color: [1.0, 0.0, 0.0, 1.0],
    }]);
    renderer.queue_extension_gizmos();
    let batch = collect_gizmo_batch(&mut renderer);
    assert!(
        batch.segments.is_empty(),
        "extension gizmos must not queue during a frame override"
    );
}

#[cfg(test)]
fn collect_gizmo_batch_2d(renderer: &mut ViewportRenderer) -> acacia_gizmos::GizmoPrimitiveBatch {
    let mut batch = acacia_gizmos::GizmoPrimitiveBatch::default();
    let config = acacia_gizmos::GizmoConfigStore::default();
    if let Some(gizmos) = renderer.app.world.get_resource::<acacia_gizmos::Gizmos2D>() {
        acacia_gizmos::engine::collect_gizmos_2d(&gizmos, &config, &mut batch);
    }
    batch
}

#[test]
fn tool_handles_queue_onto_matching_2d_or_3d_gizmos_with_theme_palette() {
    use acacia_editor_host::viewport_contract::ViewportViewMode;
    use acacia_editor_host::world_view::ToolHandleOverlayVisual;
    use acacia_editor_protocol::viewport::{GizmoMarkerShape as ProtocolMarkerShape, ToolHandle};

    let handles = vec![
        ToolHandle::free_move_2d(1, [0.0, 0.0])
            .with_size_px(10.0)
            .with_shape(ProtocolMarkerShape::Square),
        ToolHandle::radius_2d(2, [1.0, 0.0], 0.5),
        ToolHandle::free_move_3d(3, [0.0, 0.0, 0.0])
            .with_size_px(10.0)
            .with_shape(ProtocolMarkerShape::Diamond),
        ToolHandle::axis_slider(4, [0.0, 0.0, 0.0], [1.0, 0.0, 0.0]),
    ];

    // 3D view queues only 3D handles onto Gizmos3D and ignores 2D handles.
    let mut renderer_3d = ViewportRenderer::new_without_gpu(64, 64);
    renderer_3d.app.add_plugin(acacia_gizmos::GizmosPlugin);
    renderer_3d.set_view_mode(ViewportViewMode::D3);
    renderer_3d.set_tool_handles(handles.clone(), ToolHandleOverlayVisual::default());
    renderer_3d.queue_tool_handles();
    let base_batch3 = collect_gizmo_batch(&mut renderer_3d);
    let base_batch3_2d = collect_gizmo_batch_2d(&mut renderer_3d);
    assert!(base_batch3_2d.markers.is_empty() && base_batch3_2d.segments.is_empty());
    assert!(!base_batch3.markers.is_empty(), "expected 3D FreeMove3D marker");
    assert!(!base_batch3.segments.is_empty(), "expected 3D AxisSlider segments");
    let palette = super::super::gizmo::transform_gizmo_palette(&renderer_3d.palette());
    assert_eq!(base_batch3.markers[0].color, palette.rect_border.to_linear().to_array());

    // Hovering handle 3 brightens its theme color toward white.
    renderer_3d
        .app
        .world
        .get_resource_mut::<acacia_gizmos::Gizmos3D>()
        .unwrap()
        .clear();
    renderer_3d.set_tool_handles(
        handles.clone(),
        ToolHandleOverlayVisual {
            hovered: Some(3),
            ..ToolHandleOverlayVisual::default()
        },
    );
    renderer_3d.queue_tool_handles();
    let hovered_batch3 = collect_gizmo_batch(&mut renderer_3d);
    assert_ne!(
        hovered_batch3.markers[0].color, base_batch3.markers[0].color,
        "hovered handle must brighten its editor theme color"
    );

    // 2D view queues only 2D handles onto Gizmos2D and ignores 3D handles.
    let mut renderer_2d = ViewportRenderer::new_without_gpu(64, 64);
    renderer_2d.app.add_plugin(acacia_gizmos::GizmosPlugin);
    renderer_2d.set_view_mode(ViewportViewMode::D2);
    renderer_2d.set_tool_handles(
        handles,
        ToolHandleOverlayVisual {
            active: Some(1),
            hovered: Some(1),
            ..ToolHandleOverlayVisual::default()
        },
    );
    renderer_2d.queue_tool_handles();
    let batch2 = collect_gizmo_batch_2d(&mut renderer_2d);
    let batch2_3d = collect_gizmo_batch(&mut renderer_2d);
    assert!(batch2_3d.markers.is_empty() && batch2_3d.segments.is_empty());
    assert!(!batch2.markers.is_empty(), "expected 2D FreeMove2D/Radius2D markers");
    assert!(!batch2.segments.is_empty(), "expected 2D Radius2D segments");
    assert_eq!(
        batch2.markers[0].color,
        palette.active.to_linear().to_array(),
        "active handle must use editor theme active color"
    );
}

#[test]
fn pixel_snap_2d_step_follows_enabled_argument_even_when_cached_flag_is_true() {
    use acacia_editor_host::viewport_contract::ViewportViewMode;
    use acacia_editor_host::world_view::WorldView;
    use acacia_editor_host::world_view::view2d::WorldView2d;

    struct SnapView2d {
        camera: Entity,
    }

    impl WorldView2d for SnapView2d {
        fn camera(&self) -> Entity {
            self.camera
        }
        fn active(&self, _world: &acacia_ecs::World) -> bool {
            true
        }
        fn configure(&mut self, _world: &mut acacia_ecs::World, _size: [u32; 2]) {}
        fn disable(&mut self, _world: &mut acacia_ecs::World) {}
        fn bounds(&self, _world: &acacia_ecs::World, _size: [u32; 2]) -> Option<acacia_core::Rect> {
            Some(acacia_core::Rect::from_min_max(
                Vector2::splat(-4.0),
                Vector2::splat(4.0),
            ))
        }
        fn pan(&mut self, _world: &acacia_ecs::World, _dx: f32, _dy: f32, _size: [u32; 2]) {}
        fn zoom(&mut self, _world: &acacia_ecs::World, _factor: f32, _size: [u32; 2]) {}
        fn fly(&mut self, _world: &acacia_ecs::World, _direction: Vec3, _dt: f32, _size: [u32; 2]) {}
        fn frame(&mut self, _world: &acacia_ecs::World, _size: [u32; 2], _center: Vec2, _height: Option<f32>) {}
        fn screen_to_world(&self, _world: &acacia_ecs::World, _size: [u32; 2], _point: Vec2) -> Option<Vec2> {
            None
        }
        fn render_alone(&self, _world: &mut acacia_ecs::World, _alone: bool) {}
        fn runtime_background(&self, _world: &acacia_ecs::World) -> Option<acacia_core::Color> {
            None
        }
        fn tone_mapped(&self, _world: &acacia_ecs::World) -> bool {
            false
        }
        fn runtime_camera_status(&self, _world: &acacia_ecs::World, _output: &str) -> Option<String> {
            None
        }
        fn runtime_camera_count(&self, _world: &acacia_ecs::World) -> usize {
            0
        }
        fn runtime_camera_bounds(
            &self,
            _world: &acacia_ecs::World,
            _size: [u32; 2],
        ) -> Option<(Entity, acacia_core::Rect)> {
            None
        }
        fn camera_bounds(
            &self,
            _world: &acacia_ecs::World,
            _entity: Entity,
            _size: [u32; 2],
        ) -> Option<acacia_core::Rect> {
            None
        }
        fn camera_guides(&self, _world: &acacia_ecs::World, _size: [u32; 2]) -> Vec<(Entity, acacia_core::Rect)> {
            Vec::new()
        }
        fn select_composition(&self, _world: &mut acacia_ecs::World, _enabled: bool) -> bool {
            false
        }
        fn has_surface(&self, _world: &acacia_ecs::World) -> bool {
            false
        }
        fn pixels_per_unit(&self, _world: &acacia_ecs::World) -> Option<f32> {
            Some(50.0)
        }
        fn position(&self) -> Vec2 {
            Vec2::ZERO
        }
        fn world_height(&self) -> Option<f32> {
            Some(8.0)
        }
    }

    let mut renderer = ViewportRenderer::new_without_gpu(64, 64);
    let cam = renderer.app.world.spawn();
    renderer.view_2d = Some(Box::new(SnapView2d { camera: cam }));
    renderer.set_view_mode(ViewportViewMode::D2);
    renderer.set_pixel_snap_2d(true);

    assert_eq!(
        WorldView::pixel_snap_2d_step(&renderer, false),
        None,
        "disabling pixel_snap_2d in session must not stay stuck on cached flag"
    );
    assert_eq!(WorldView::pixel_snap_2d_step(&renderer, true), Some(1.0 / 50.0));
}
