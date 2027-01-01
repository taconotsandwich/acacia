use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{
    Aabb3D, Color, GizmoTool, NodePose2D, NodePose3D, Quaternion, Rect, TransformSpace, Vector2, Vector3,
};
use glam::{Quat, Vec2, Vec3};

use crate::{
    GizmoCameraView, GizmoConfigStore, GizmoMarkerShape, GizmoPrimitiveBatch, Gizmos2D, Gizmos3D, HandleInput,
    HandleState, Handles2D, Handles3D, TransformGizmoPalette, TransformGizmoPart, TransformGizmoState,
    draw_transform_gizmo_2d, draw_transform_gizmo_3d, grazing_fade, hit_test_transform_gizmo,
    hit_test_transform_gizmo_2d, octant_signs, snap_scalar,
};

#[test]
fn camera_dp_scale_keeps_constant_screen_size_across_depths() {
    let cam = GizmoCameraView::perspective(
        Vec3::new(0.0, 0.0, 10.0),
        Vec3::ZERO,
        Vec3::Y,
        core::f32::consts::FRAC_PI_3,
        Vec2::new(1280.0, 720.0),
        0.1,
        1000.0,
    );
    let s1 = cam.dp_scale_at(Vec3::new(0.0, 0.0, 0.0), 96.0);
    let s2 = cam.dp_scale_at(Vec3::new(0.0, 0.0, -10.0), 96.0);
    assert!((s2 - 2.0 * s1).abs() < 1e-3);
}

#[test]
fn octant_planes_grazing_fade_and_snap_behave_accurately() {
    let signs = octant_signs(Vec3::ZERO, Vec3::new(-4.0, 5.0, -6.0), Vec3::X, Vec3::Y, Vec3::Z);
    assert_eq!(signs, (-1.0, 1.0, -1.0));
    assert_eq!(grazing_fade(Vec3::Z, Vec3::Z), 0.0);
    assert_eq!(grazing_fade(Vec3::X, Vec3::Z), 1.0);
    assert!((snap_scalar(1.74, 0.5) - 1.5).abs() < 1e-5);
}

#[test]
fn transform_gizmo_hits_and_draws_all_tools() {
    let cam = GizmoCameraView::perspective(
        Vec3::new(4.0, 4.0, 6.0),
        Vec3::ZERO,
        Vec3::Y,
        core::f32::consts::FRAC_PI_4,
        Vec2::new(1000.0, 800.0),
        0.1,
        500.0,
    );
    let pose = NodePose3D::IDENTITY;
    let origin_px = cam.world_to_screen(pose.position.to_glam()).expect("origin visible");
    assert_eq!(
        hit_test_transform_gizmo(pose, GizmoTool::Move, TransformSpace::Global, &cam, origin_px),
        TransformGizmoPart::Uniform
    );

    let scale = cam.dp_scale_at(pose.position.to_glam(), 96.0);
    let x_mid_px = cam.world_to_screen(Vec3::X * (scale * 0.7)).expect("x stem visible");
    assert_eq!(
        hit_test_transform_gizmo(pose, GizmoTool::Move, TransformSpace::Global, &cam, x_mid_px),
        TransformGizmoPart::AxisX
    );

    let mut g = Gizmos3D::new();
    for tool in [
        GizmoTool::Move,
        GizmoTool::Rotate,
        GizmoTool::Scale,
        GizmoTool::Universal,
        GizmoTool::Rect,
    ] {
        let mut state = TransformGizmoState {
            tool,
            pose: NodePose3D::new(Vector3::new(0.0, 1.0, 0.0), Quaternion::IDENTITY, Vector3::ONE),
            drag_active: true,
            drag_delta_angle: 0.6,
            active: TransformGizmoPart::AxisY,
            ..Default::default()
        };
        if tool == GizmoTool::Universal {
            state.hovered = TransformGizmoPart::PlaneXY;
        }
        draw_transform_gizmo_3d(&mut g, &state, &cam, &TransformGizmoPalette::default());
    }
    assert!(g.recorder.total_segments() > 20);
    assert!(g.recorder.total_triangles() > 0);
}

#[test]
fn immediate_handles_slider_and_button_interact_cleanly() {
    let cam = GizmoCameraView::perspective(
        Vec3::new(0.0, 0.0, 8.0),
        Vec3::ZERO,
        Vec3::Y,
        core::f32::consts::FRAC_PI_3,
        Vec2::new(800.0, 600.0),
        0.1,
        200.0,
    );
    let mut g = Gizmos3D::new();
    let mut handles = HandleState::default();
    let mut pos = Vec3::ZERO;
    let scale = cam.dp_scale_at(pos, 72.0);
    let tip_px = cam.world_to_screen(Vec3::X * scale).expect("tip");

    handles.begin_frame(tip_px, true);
    let mut input = HandleInput {
        camera: &cam,
        state: &mut handles,
    };
    let res = Handles3D::axis_slider(1, &mut g, &mut input, pos, Vec3::X, Color::RED);
    assert!(res.started);
    pos = res.value;
    handles.end_frame();

    handles.begin_frame(tip_px + Vec2::new(40.0, 0.0), true);
    let mut input = HandleInput {
        camera: &cam,
        state: &mut handles,
    };
    let res2 = Handles3D::axis_slider(1, &mut g, &mut input, pos, Vec3::X, Color::RED);
    assert!(res2.changed);
    assert!(res2.value.x > pos.x);
    handles.end_frame();

    let btn_px = cam.world_to_screen(Vec3::new(0.0, 2.0, 0.0)).expect("btn");
    handles.begin_frame(btn_px, false);
    let mut input = HandleInput {
        camera: &cam,
        state: &mut handles,
    };
    assert!(!Handles3D::button(
        2,
        &mut g,
        &mut input,
        Vec3::new(0.0, 2.0, 0.0),
        12.0,
        GizmoMarkerShape::Dot,
        Color::GREEN
    ));
    handles.end_frame();
}

#[test]
fn screen_ray_project_onto_plane_and_handles_work_across_rotations_and_2d_radius() {
    let cam = GizmoCameraView::perspective(
        Vec3::new(0.0, 0.0, 10.0),
        Vec3::ZERO,
        Vec3::Y,
        core::f32::consts::FRAC_PI_3,
        Vec2::new(800.0, 600.0),
        0.1,
        200.0,
    );
    let (center_origin, center_dir) = cam.screen_ray(Vec2::new(400.0, 300.0));
    assert!(
        center_origin.abs_diff_eq(Vec3::new(0.0, 0.0, 9.9), 1e-4),
        "perspective ray starts on near plane 0.1 ahead of eye, got {center_origin:?}"
    );
    assert!(center_dir.abs_diff_eq(-Vec3::Z, 1e-4));
    let (_, top_dir) = cam.screen_ray(Vec2::new(400.0, 0.0));
    assert!(top_dir.y > 0.1);
    let ortho = GizmoCameraView::orthographic_2d(Vec2::ZERO, 10.0, Vec2::new(800.0, 600.0));
    let (left_o, left_d) = ortho.screen_ray(Vec2::new(200.0, 300.0));
    let (right_o, right_d) = ortho.screen_ray(Vec2::new(600.0, 300.0));
    assert!(
        left_d.abs_diff_eq(right_d, 1e-4) && left_d.abs_diff_eq(-Vec3::Z, 1e-4),
        "2D rays share their direction: {left_d:?} vs {right_d:?}"
    );
    assert!(
        right_o.x > left_o.x && left_o.y.abs() < 1e-4 && right_o.y.abs() < 1e-4,
        "2D rays differ in origin: {left_o:?} vs {right_o:?}"
    );
    assert!(
        cam.project_onto_plane(Vec2::new(400.0, 300.0), Vec3::ZERO, Vec3::Z)
            .unwrap()
            .abs_diff_eq(Vec3::ZERO, 1e-4)
    );

    let mut g = Gizmos3D::new();
    let mut handles = HandleState::default();
    handles.begin_frame(Vec2::ZERO, false);
    let mut input = HandleInput {
        camera: &cam,
        state: &mut handles,
    };
    assert!(!Handles3D::button(
        99,
        &mut g,
        &mut input,
        Vec3::new(50.0, 50.0, 0.0),
        8.0,
        GizmoMarkerShape::Dot,
        Color::WHITE
    ));
    assert_eq!(handles.hovered, None);
    handles.end_frame();

    let r = cam.dp_scale_at(Vec3::ZERO, 78.0);
    let start_ang = 0.4_f32;
    let end_ang = 0.7_f32;
    let start_px = cam
        .world_to_screen(Vec3::new(start_ang.cos(), start_ang.sin(), 0.0) * r)
        .unwrap();
    let end_px = cam
        .world_to_screen(Vec3::new(end_ang.cos(), end_ang.sin(), 0.0) * r)
        .unwrap();
    let mut rot_state = HandleState::default();
    rot_state.begin_frame(start_px, true);
    let mut input = HandleInput {
        camera: &cam,
        state: &mut rot_state,
    };
    let r0 = Handles3D::rotation_disc(3, &mut g, &mut input, Vec3::ZERO, Vec3::Z, Quat::IDENTITY, Color::BLUE);
    assert!(r0.started);
    rot_state.end_frame();

    rot_state.begin_frame(end_px, true);
    let mut input = HandleInput {
        camera: &cam,
        state: &mut rot_state,
    };
    let r1 = Handles3D::rotation_disc(3, &mut g, &mut input, Vec3::ZERO, Vec3::Z, r0.value, Color::BLUE);
    assert!(r1.changed);
    assert!(r1.value.abs_diff_eq(Quat::from_rotation_z(end_ang - start_ang), 1e-2));
    rot_state.end_frame();

    let cam2 = GizmoCameraView::orthographic_2d(Vec2::ZERO, 10.0, Vec2::new(800.0, 600.0));
    let mut g2 = Gizmos2D::new();
    let mut rad_state = HandleState::default();
    let knob_px = cam2.world_to_screen(Vec3::new(2.0, 0.0, 0.0)).unwrap();
    rad_state.begin_frame(knob_px, true);
    let mut input = HandleInput {
        camera: &cam2,
        state: &mut rad_state,
    };
    let rad_res = Handles2D::radius_handle(4, &mut g2, &mut input, Vec2::ZERO, 2.0, Color::RED);
    assert!(rad_res.started);
    rad_state.end_frame();
}

#[test]
fn transform_gizmo_grazing_threshold_widths_planes_rect_and_2d_paths() {
    let cam_graze = GizmoCameraView::perspective(
        Vec3::new(10.0, f32::from_bits(0x3f84_8eb1), 0.0),
        Vec3::ZERO,
        Vec3::Z,
        core::f32::consts::FRAC_PI_3,
        Vec2::new(800.0, 600.0),
        0.1,
        200.0,
    );
    let view_dir = (cam_graze.position - Vec3::ZERO).normalize();
    assert_eq!(grazing_fade(Vec3::X, view_dir), 0.05_f32);
    let scale = cam_graze.dp_scale_at(Vec3::ZERO, 96.0);
    let x_px = cam_graze.world_to_screen(Vec3::X * (scale * 1.15)).unwrap();
    assert_eq!(
        hit_test_transform_gizmo(
            NodePose3D::IDENTITY,
            GizmoTool::Universal,
            TransformSpace::Global,
            &cam_graze,
            x_px
        ),
        TransformGizmoPart::AxisX
    );

    let cam = GizmoCameraView::perspective(
        Vec3::new(4.0, 4.0, 6.0),
        Vec3::ZERO,
        Vec3::Y,
        core::f32::consts::FRAC_PI_4,
        Vec2::new(1000.0, 800.0),
        0.1,
        500.0,
    );
    let mut g_move = Gizmos3D::new();
    let offset_pose = NodePose3D::new(Vector3::new(10.0, 10.0, 10.0), Quaternion::IDENTITY, Vector3::ONE);
    let move_scale = cam.dp_scale_at(offset_pose.position.to_glam(), 96.0);
    let state = TransformGizmoState {
        tool: GizmoTool::Move,
        hovered: TransformGizmoPart::AxisX,
        pose: offset_pose,
        ..Default::default()
    };
    draw_transform_gizmo_3d(&mut g_move, &state, &cam, &TransformGizmoPalette::default());
    let mut batch = GizmoPrimitiveBatch::default();
    g_move.collect_into(&GizmoConfigStore::new(), &mut batch);
    let hot_width = crate::transform_gizmo::LINE_WIDTH_PX + crate::transform_gizmo::HOT_WIDTH_GAIN_PX;
    assert!(batch.segments.iter().any(|s| (s.width_px - hot_width).abs() < 1e-4));
    assert!(
        batch
            .segments
            .iter()
            .any(|s| (s.width_px - crate::transform_gizmo::LINE_WIDTH_PX).abs() < 1e-4)
    );
    assert!(batch.segments.iter().any(|s| {
        s.color[3] == crate::transform_gizmo::PLANE_OUTLINE_ALPHA
            && (s.width_px - crate::transform_gizmo::THIN_LINE_WIDTH_PX).abs() < 1e-4
    }));
    let p_max = move_scale * 0.42;
    let plane_xy_corner = offset_pose.position - (Vec3::X * p_max).to_script() - (Vec3::Y * p_max).to_script();
    assert!(
        batch
            .segments
            .iter()
            .any(|seg| Vec3::from_slice(&seg.b[..3]).abs_diff_eq(plane_xy_corner.to_glam(), 1e-3))
    );

    let mut g_rect = Gizmos3D::new();
    let rect_state = TransformGizmoState {
        tool: GizmoTool::Rect,
        pose: NodePose3D::IDENTITY,
        ..Default::default()
    };
    draw_transform_gizmo_3d(&mut g_rect, &rect_state, &cam, &TransformGizmoPalette::default());
    assert_eq!(g_rect.recorder.total_segments(), 4);
    assert_eq!(g_rect.recorder.total_markers(), 4);

    let cam2 = GizmoCameraView::orthographic_2d(Vec2::new(3.0, 4.0), 10.0, Vec2::new(800.0, 600.0));
    let pose2 = NodePose2D::new(Vector2::new(3.0, 4.0), 0.0, Vector2::ONE);
    let scale2 = cam2.dp_scale_at(pose2.position.to_glam().extend(0.0), 84.0);
    let mut g2 = Gizmos2D::new();
    let state2 = TransformGizmoState {
        tool: GizmoTool::Move,
        pose: NodePose3D::new(
            pose2.position.to_glam().extend(0.0).to_script(),
            Quaternion::IDENTITY,
            Vector3::ONE,
        ),
        ..Default::default()
    };
    draw_transform_gizmo_2d(
        &mut g2,
        &state2,
        Vec2::splat(2.0),
        &cam2,
        &TransformGizmoPalette::default(),
    );
    let mut batch2 = GizmoPrimitiveBatch::default();
    g2.collect_into(&GizmoConfigStore::new(), &mut batch2);
    let y_start = pose2.position + (Vec2::Y * (scale2 * 0.14)).to_script();
    let y_tip = pose2.position + (Vec2::Y * scale2).to_script();
    assert!(batch2.segments.iter().any(|s| {
        (s.a[0] - y_start.x).abs() < 1e-3
            && (s.a[1] - y_start.y).abs() < 1e-3
            && (s.b[0] - y_tip.x).abs() < 1e-3
            && (s.b[1] - y_tip.y).abs() < 1e-3
    }));

    let plane_px = cam2
        .world_to_screen(pose2.position.to_glam().extend(0.0) + Vec3::new(1.0, 1.0, 0.0) * (scale2 * 0.28))
        .unwrap();
    assert_eq!(
        hit_test_transform_gizmo_2d(pose2, GizmoTool::Move, TransformSpace::Global, &cam2, plane_px),
        TransformGizmoPart::PlaneXY
    );
}

#[test]
fn handles_draw_idle_hovered_and_dragged_in_the_palette_colors() {
    let cam = GizmoCameraView::perspective(
        Vec3::new(0.0, 0.0, 8.0),
        Vec3::ZERO,
        Vec3::Y,
        core::f32::consts::FRAC_PI_3,
        Vec2::new(800.0, 600.0),
        0.1,
        200.0,
    );
    let palette = TransformGizmoPalette::default();
    let tip_px = cam
        .world_to_screen(Vec3::X * cam.dp_scale_at(Vec3::ZERO, 72.0))
        .expect("tip");
    let mut handles = HandleState::default();
    let mut drawn = |cursor_px: Vec2, down: bool| {
        let mut g = Gizmos3D::new();
        handles.begin_frame(cursor_px, down);
        let mut input = HandleInput {
            camera: &cam,
            state: &mut handles,
        };
        Handles3D::axis_slider(1, &mut g, &mut input, Vec3::ZERO, Vec3::X, Color::RED);
        handles.end_frame();
        let mut batch = GizmoPrimitiveBatch::default();
        g.collect_into(&GizmoConfigStore::new(), &mut batch);
        batch.segments[0].color
    };

    assert_eq!(
        drawn(tip_px + Vec2::splat(200.0), false),
        Color::RED.to_linear().to_array()
    );
    assert_eq!(drawn(tip_px, false), palette.hovered(Color::RED).to_linear().to_array());
    assert_eq!(drawn(tip_px, true), palette.active.to_linear().to_array());
}

#[test]
fn camera_view_sizes_are_logical_pixels() {
    let cam = GizmoCameraView::perspective(
        Vec3::new(4.0, 4.0, 6.0),
        Vec3::ZERO,
        Vec3::Y,
        core::f32::consts::FRAC_PI_4,
        Vec2::new(1000.0, 800.0),
        0.1,
        500.0,
    );
    assert_eq!(cam.scale_factor, 1.0);
    assert_eq!(cam.px(3.0), 3.0);
    let doubled = cam.with_scale_factor(2.0);
    assert_eq!(doubled.px(3.0), 6.0);
    assert!((doubled.dp_scale_at(Vec3::ZERO, 96.0) - 2.0 * cam.dp_scale_at(Vec3::ZERO, 96.0)).abs() < 1e-4);
    for invalid in [0.0, -2.0, f32::NAN, f32::INFINITY] {
        assert_eq!(doubled.with_scale_factor(invalid).scale_factor, 1.0);
    }

    let state = TransformGizmoState {
        tool: GizmoTool::Rect,
        pose: NodePose3D::IDENTITY,
        ..Default::default()
    };
    let mut gizmos = Gizmos3D::new();
    draw_transform_gizmo_3d(&mut gizmos, &state, &doubled, &TransformGizmoPalette::default());
    let mut batch = GizmoPrimitiveBatch::default();
    gizmos.collect_into(&GizmoConfigStore::new(), &mut batch);
    assert!(
        batch
            .segments
            .iter()
            .all(|s| (s.width_px - 2.0 * crate::transform_gizmo::THIN_LINE_WIDTH_PX).abs() < 1e-4)
    );
    assert!(batch.markers.iter().all(|m| (m.pos_size[3] - 16.0).abs() < 1e-4));
    assert_eq!(batch.markers.len(), 4);

    let flat = GizmoCameraView::orthographic_2d(Vec2::ZERO, 10.0, Vec2::new(800.0, 600.0));
    let below_origin = Vec2::new(400.0, 315.0);
    let hit = |camera: &GizmoCameraView| {
        hit_test_transform_gizmo_2d(
            NodePose2D::new(Vector2::ZERO, 0.0, Vector2::ONE),
            GizmoTool::Move,
            TransformSpace::Global,
            camera,
            below_origin,
        )
    };
    assert_eq!(hit(&flat), TransformGizmoPart::None);
    assert_eq!(hit(&flat.with_scale_factor(2.0)), TransformGizmoPart::Uniform);
}

#[test]
fn handle_markers_and_hit_radii_are_logical_pixels() {
    let cam = GizmoCameraView::orthographic_2d(Vec2::ZERO, 10.0, Vec2::new(800.0, 600.0));
    let knob_px = cam.world_to_screen(Vec3::new(2.0, 0.0, 0.0)).unwrap();
    let near_px = knob_px + Vec2::new(0.0, 14.0);
    let grab = |camera: &GizmoCameraView| {
        let mut gizmos = Gizmos2D::new();
        let mut state = HandleState::default();
        state.begin_frame(near_px, true);
        let mut input = HandleInput {
            camera,
            state: &mut state,
        };
        let started = Handles2D::radius_handle(4, &mut gizmos, &mut input, Vec2::ZERO, 2.0, Color::RED).started;
        let mut batch = GizmoPrimitiveBatch::default();
        gizmos.collect_into(&GizmoConfigStore::new(), &mut batch);
        (started, batch.markers[0].pos_size[3])
    };
    let (started, size) = grab(&cam);
    let (doubled_started, doubled_size) = grab(&cam.with_scale_factor(2.0));
    assert!(!started);
    assert!(doubled_started);
    assert_eq!(doubled_size, 2.0 * size);
}

#[test]
fn hovered_parts_move_toward_white_in_oklab() {
    let palette = TransformGizmoPalette::default();
    let bytes = |c: Color| [c.r(), c.g(), c.b()].map(|v| (v * 255.0).round() as u8);
    assert_eq!(bytes(palette.hovered(palette.axis_x)), [0xff, 0xa3, 0x9e]);
    assert_eq!(bytes(palette.hovered(palette.axis_y)), [0xac, 0xe6, 0xb6]);
    assert_eq!(bytes(palette.hovered(palette.axis_z)), [0xa1, 0xd0, 0xff]);
    assert_eq!(palette.hovered(palette.plane_xy).a(), palette.plane_xy.a());

    let unmixed = TransformGizmoPalette {
        hover_white_mix: 0.0,
        ..palette
    };
    assert_eq!(bytes(unmixed.hovered(palette.axis_y)), [0x7b, 0xd8, 0x8f]);
    let white = TransformGizmoPalette {
        hover_white_mix: 2.0,
        ..palette
    };
    assert_eq!(bytes(white.hovered(palette.axis_y)), [0xff, 0xff, 0xff]);
}

#[test]
fn drag_guides_are_dashed_four_on_four() {
    let cam = GizmoCameraView::perspective(
        Vec3::new(4.0, 4.0, 6.0),
        Vec3::ZERO,
        Vec3::Y,
        core::f32::consts::FRAC_PI_4,
        Vec2::new(1000.0, 800.0),
        0.1,
        500.0,
    );
    let state = TransformGizmoState {
        tool: GizmoTool::Move,
        active: TransformGizmoPart::AxisX,
        drag_active: true,
        start_pose: NodePose3D::IDENTITY,
        pose: NodePose3D::new(Vector3::UNIT_X, Quaternion::IDENTITY, Vector3::ONE),
        ..Default::default()
    };
    let palette = TransformGizmoPalette::default();
    let mut gizmos = Gizmos3D::new();
    draw_transform_gizmo_3d(&mut gizmos, &state, &cam.with_scale_factor(2.0), &palette);
    let mut batch = GizmoPrimitiveBatch::default();
    gizmos.collect_into(&GizmoConfigStore::new(), &mut batch);
    let guide = palette.guide.to_linear().to_array();
    let guide_segment = batch
        .segments
        .iter()
        .find(|s| s.color == guide)
        .expect("a drag guide segment");
    assert_eq!(
        guide_segment.dash_period_px,
        2.0 * 2.0 * crate::transform_gizmo::GUIDE_DASH_PX
    );
    assert_eq!(guide_segment.width_px, 2.0 * crate::transform_gizmo::THIN_LINE_WIDTH_PX);
}

#[test]
fn handles_3d_free_move_adds_drag_delta_to_position() {
    let cam = GizmoCameraView::perspective(
        Vec3::new(0.0, 0.0, 10.0),
        Vec3::ZERO,
        Vec3::Y,
        core::f32::consts::FRAC_PI_3,
        Vec2::new(800.0, 600.0),
        0.1,
        200.0,
    );
    let mut g = Gizmos3D::new();
    let mut state = HandleState::default();
    let start_pos = Vec3::new(1.0, 2.0, 0.0);
    let start_px = cam.world_to_screen(start_pos).expect("start visible");

    state.begin_frame(start_px, true);
    let mut input = HandleInput {
        camera: &cam,
        state: &mut state,
    };
    let res1 = Handles3D::free_move(1, &mut g, &mut input, start_pos, Color::WHITE);
    assert!(res1.started);
    state.end_frame();

    let target_pos = Vec3::new(2.5, 3.0, 0.0);
    let next_px = cam.world_to_screen(target_pos).expect("target visible");
    state.begin_frame(next_px, true);
    let mut input = HandleInput {
        camera: &cam,
        state: &mut state,
    };
    let res2 = Handles3D::free_move(1, &mut g, &mut input, start_pos, Color::WHITE);
    assert!(res2.changed);
    assert!(res2.value.abs_diff_eq(target_pos, 1e-3));
    state.end_frame();
}

#[test]
fn handles_3d_bounds_handle_clamps_max_x_above_min_x() {
    let cam = GizmoCameraView::perspective(
        Vec3::new(0.0, 0.0, 10.0),
        Vec3::ZERO,
        Vec3::Y,
        core::f32::consts::FRAC_PI_3,
        Vec2::new(800.0, 600.0),
        0.1,
        200.0,
    );
    let mut g = Gizmos3D::new();
    let mut state = HandleState::default();
    let bounds = Aabb3D::new(Vector3::new(-1.0, -1.0, -1.0), Vector3::new(1.0, 1.0, 1.0));
    let face_px = cam.world_to_screen(Vec3::new(1.0, 0.0, 0.0)).expect("face visible");

    state.begin_frame(face_px, true);
    let mut input = HandleInput {
        camera: &cam,
        state: &mut state,
    };
    let res1 = Handles3D::bounds_handle(10, &mut g, &mut input, bounds, Color::WHITE);
    assert!(res1.started);
    state.end_frame();

    let drag_px = cam.world_to_screen(Vec3::new(-3.0, 0.0, 0.0)).expect("drag visible");
    state.begin_frame(drag_px, true);
    let mut input = HandleInput {
        camera: &cam,
        state: &mut state,
    };
    let res2 = Handles3D::bounds_handle(10, &mut g, &mut input, bounds, Color::WHITE);
    assert!(res2.changed);
    assert!(!res2.value.is_empty());
    assert!((res2.value.max().x - (-0.99)).abs() < 1e-4);
    state.end_frame();
}

#[test]
fn handles_2d_bounds_handle_clamps_min_x_below_max_x() {
    let cam = GizmoCameraView::orthographic_2d(Vec2::new(2.0, 0.0), 10.0, Vec2::new(800.0, 600.0));
    let mut g = Gizmos2D::new();
    let mut state = HandleState::default();
    let bounds = Rect::from_min_max(Vector2::new(1.0, -1.0), Vector2::new(3.0, 1.0));
    let edge_px = cam.world_to_screen(Vec3::new(1.0, 0.0, 0.0)).expect("edge visible");

    state.begin_frame(edge_px, true);
    let mut input = HandleInput {
        camera: &cam,
        state: &mut state,
    };
    let res1 = Handles2D::bounds_handle(20, &mut g, &mut input, bounds, Color::WHITE);
    assert!(res1.started);
    state.end_frame();

    let drag_px = cam.world_to_screen(Vec3::new(5.0, 0.0, 0.0)).expect("drag visible");
    state.begin_frame(drag_px, true);
    let mut input = HandleInput {
        camera: &cam,
        state: &mut state,
    };
    let res2 = Handles2D::bounds_handle(20, &mut g, &mut input, bounds, Color::WHITE);
    assert!(res2.changed);
    assert!(!res2.value.is_empty());
    assert!((res2.value.x() - 2.99).abs() < 1e-4);
    state.end_frame();
}

#[test]
fn transform_gizmo_3d_scale_axis_endpoints_and_plane_corners_use_exact_scale() {
    let cam = GizmoCameraView::perspective(
        Vec3::new(4.0, 4.0, 6.0),
        Vec3::ZERO,
        Vec3::Y,
        core::f32::consts::FRAC_PI_4,
        Vec2::new(1000.0, 800.0),
        0.1,
        500.0,
    );
    let scale_at_origin = cam.dp_scale_at(Vec3::ZERO, 96.0);
    let scale_state = TransformGizmoState {
        tool: GizmoTool::Scale,
        pose: NodePose3D::IDENTITY,
        ..Default::default()
    };
    let mut g_scale = Gizmos3D::new();
    draw_transform_gizmo_3d(&mut g_scale, &scale_state, &cam, &TransformGizmoPalette::default());
    let mut scale_batch = GizmoPrimitiveBatch::default();
    g_scale.collect_into(&GizmoConfigStore::new(), &mut scale_batch);
    let expected_start = Vec3::X * (scale_at_origin * 0.14);
    let expected_end = Vec3::X * scale_at_origin;
    assert!(scale_batch.segments.iter().any(|seg| {
        Vec3::from_slice(&seg.a[..3]).abs_diff_eq(expected_start, 1e-4)
            && Vec3::from_slice(&seg.b[..3]).abs_diff_eq(expected_end, 1e-4)
    }));

    let offset_pose = NodePose3D::new(Vector3::new(10.0, 10.0, 10.0), Quaternion::IDENTITY, Vector3::ONE);
    let move_scale = cam.dp_scale_at(offset_pose.position.to_glam(), 96.0);
    let move_state = TransformGizmoState {
        tool: GizmoTool::Move,
        pose: offset_pose,
        ..Default::default()
    };
    let mut g_move = Gizmos3D::new();
    draw_transform_gizmo_3d(&mut g_move, &move_state, &cam, &TransformGizmoPalette::default());
    let mut move_batch = GizmoPrimitiveBatch::default();
    g_move.collect_into(&GizmoConfigStore::new(), &mut move_batch);
    let p_min = move_scale * 0.22;
    let p_max = move_scale * 0.42;
    let plane_xy_q3 = offset_pose.position - (Vec3::X * p_min).to_script() - (Vec3::Y * p_max).to_script();
    assert!(
        move_batch
            .segments
            .iter()
            .any(|seg| Vec3::from_slice(&seg.b[..3]).abs_diff_eq(plane_xy_q3.to_glam(), 1e-3))
    );
}

#[test]
fn transform_gizmo_2d_rotate_draws_delta_sector_only_above_threshold() {
    let cam = GizmoCameraView::orthographic_2d(Vec2::ZERO, 10.0, Vec2::new(800.0, 600.0));
    let palette = TransformGizmoPalette::default();

    let active_state = TransformGizmoState {
        tool: GizmoTool::Rotate,
        drag_active: true,
        drag_delta_angle: 0.6,
        ..Default::default()
    };
    let mut g_active = Gizmos2D::new();
    draw_transform_gizmo_2d(&mut g_active, &active_state, Vec2::ONE, &cam, &palette);
    assert!(g_active.recorder.total_triangles() > 0);

    let zero_state = TransformGizmoState {
        tool: GizmoTool::Rotate,
        drag_active: true,
        drag_delta_angle: 0.0,
        ..Default::default()
    };
    let mut g_zero = Gizmos2D::new();
    draw_transform_gizmo_2d(&mut g_zero, &zero_state, Vec2::ONE, &cam, &palette);
    assert_eq!(g_zero.recorder.total_triangles(), 0);
}
