use acacia_core::{Aabb3D, Color, GizmoTool, NodePose3D, Rect, TransformSpace};
use glam::{Quat, Vec2, Vec3};

use crate::handles::{
    AxisSliderDrag, Bounds2DDrag, Bounds3DDrag, FreeMove2DDrag, FreeMove3DDrag, HandleVisual, Radius2DDrag,
    Radius3DDrag, RotationDiscDrag, TransformDrag, draw_axis_slider, draw_bounds_2d, draw_bounds_3d, draw_button_2d,
    draw_button_3d, draw_free_move_2d, draw_free_move_3d, draw_position_handle, draw_radius_2d, draw_radius_3d,
    draw_rotation_disc, draw_rotation_handle, draw_scale_handle, hit_test_axis_slider, hit_test_bounds_2d,
    hit_test_bounds_3d, hit_test_button_2d, hit_test_button_3d, hit_test_free_move_2d, hit_test_free_move_3d,
    hit_test_position, hit_test_radius_2d, hit_test_radius_3d, hit_test_rotation, hit_test_rotation_disc,
    hit_test_scale,
};
use crate::{
    GizmoCameraView, GizmoConfigStore, GizmoMarkerShape, GizmoPrimitiveBatch, GizmoSnapSpec, Gizmos2D, Gizmos3D,
    HandleInput, HandleState, Handles2D, Handles3D, TransformGizmoPalette, TransformGizmoPart,
};

fn cam_3d() -> GizmoCameraView {
    GizmoCameraView::perspective(
        Vec3::new(0.0, 0.0, 10.0),
        Vec3::ZERO,
        Vec3::Y,
        core::f32::consts::FRAC_PI_3,
        Vec2::new(800.0, 600.0),
        0.1,
        200.0,
    )
}

fn cam_2d() -> GizmoCameraView {
    GizmoCameraView::orthographic_2d(Vec2::ZERO, 10.0, Vec2::new(800.0, 600.0))
}

#[test]
fn position_rotation_and_scale_handles_hit_drag_and_snap() {
    let cam = GizmoCameraView::perspective(
        Vec3::new(4.0, 4.0, 6.0),
        Vec3::ZERO,
        Vec3::Y,
        core::f32::consts::FRAC_PI_4,
        Vec2::new(1000.0, 800.0),
        0.1,
        500.0,
    );
    let scale = cam.dp_scale_at(Vec3::ZERO, 96.0);
    let x_start_px = cam.world_to_screen(Vec3::X * (scale * 0.7)).unwrap();
    let x_end_px = cam.world_to_screen(Vec3::X * (scale * 0.7) + Vec3::X * 1.3).unwrap();

    // Position handle: hit + unsnapped & snapped drag strictly from start pose.
    let part = hit_test_position(Vec3::ZERO, Quat::IDENTITY, &cam, x_start_px).unwrap();
    assert_eq!(part, TransformGizmoPart::AxisX);

    let mut g = Gizmos3D::new();
    let mut state = HandleState::default();
    state.snap = GizmoSnapSpec {
        enabled: true,
        move_step: 0.5,
        rotate_rad: 15.0_f32.to_radians(),
        scale_step: 0.25,
    };
    state.begin_frame(x_start_px, true);
    let mut input = HandleInput {
        camera: &cam,
        state: &mut state,
    };
    let p0 = Handles3D::position_handle(1, &mut g, &mut input, Vec3::ZERO, Quat::IDENTITY);
    assert!(p0.started);
    state.end_frame();

    // Pass clamped/unchanged Vec3::ZERO on subsequent drags; result must not drift.
    state.begin_frame(x_end_px, true);
    let mut input = HandleInput {
        camera: &cam,
        state: &mut state,
    };
    let p1 = Handles3D::position_handle(1, &mut g, &mut input, Vec3::ZERO, Quat::IDENTITY);
    assert!(p1.changed);
    assert!((p1.value.x - 1.5).abs() < 1e-3, "snapped x={}", p1.value.x);
    assert!(p1.value.y.abs() < 1e-4 && p1.value.z.abs() < 1e-4);
    state.end_frame();

    // Dragging back to x_start_px returns exact start value with zero drift.
    state.begin_frame(x_start_px, true);
    let mut input = HandleInput {
        camera: &cam,
        state: &mut state,
    };
    let p2 = Handles3D::position_handle(1, &mut g, &mut input, Vec3::new(99.0, 0.0, 0.0), Quat::IDENTITY);
    assert!(p2.value.abs_diff_eq(Vec3::ZERO, 1e-3), "returned {:?}", p2.value);
    state.end_frame();

    // Scale handle: hit and snap factor.
    let scale_part = hit_test_scale(Vec3::ZERO, Quat::IDENTITY, &cam, x_start_px).unwrap();
    assert_eq!(scale_part, TransformGizmoPart::AxisX);
    let mut scale_state = HandleState::default();
    scale_state.snap = GizmoSnapSpec {
        enabled: true,
        scale_step: 0.25,
        ..Default::default()
    };
    scale_state.begin_frame(x_start_px, true);
    let mut input = HandleInput {
        camera: &cam,
        state: &mut scale_state,
    };
    let s0 = Handles3D::scale_handle(2, &mut g, &mut input, Vec3::ZERO, Quat::IDENTITY, Vec3::ONE);
    assert!(s0.started);
    scale_state.end_frame();

    scale_state.begin_frame(x_end_px, true);
    let mut input = HandleInput {
        camera: &cam,
        state: &mut scale_state,
    };
    let s1 = Handles3D::scale_handle(2, &mut g, &mut input, Vec3::ZERO, Quat::IDENTITY, Vec3::ONE);
    assert!(s1.changed);
    assert!(s1.value.x > 1.0);
    let snapped_step = (s1.value.x / 0.25).round() * 0.25;
    assert!((s1.value.x - snapped_step).abs() < 1e-4, "scale x={}", s1.value.x);
    scale_state.end_frame();

    // Rotation handle: hit front hemisphere of Z ring and snap angle to 15 degrees.
    let cam_front = cam_3d();
    let ring_r = cam_front.dp_scale_at(Vec3::ZERO, 96.0) * 0.92;
    let a0 = 0.6_f32;
    let a1 = a0 + 20.0_f32.to_radians();
    let r_start_px = cam_front
        .world_to_screen(Vec3::new(a0.cos(), a0.sin(), 0.0) * ring_r)
        .unwrap();
    let r_end_px = cam_front
        .world_to_screen(Vec3::new(a1.cos(), a1.sin(), 0.0) * ring_r)
        .unwrap();
    let rot_part = hit_test_rotation(Vec3::ZERO, Quat::IDENTITY, &cam_front, r_start_px).unwrap();
    assert_eq!(rot_part, TransformGizmoPart::AxisZ);

    let mut rot_state = HandleState::default();
    rot_state.snap = GizmoSnapSpec {
        enabled: true,
        rotate_rad: 15.0_f32.to_radians(),
        ..Default::default()
    };
    rot_state.begin_frame(r_start_px, true);
    let mut input = HandleInput {
        camera: &cam_front,
        state: &mut rot_state,
    };
    let r0 = Handles3D::rotation_handle(3, &mut g, &mut input, Vec3::ZERO, Quat::IDENTITY);
    assert!(r0.started);
    rot_state.end_frame();

    rot_state.begin_frame(r_end_px, true);
    let mut input = HandleInput {
        camera: &cam_front,
        state: &mut rot_state,
    };
    let r1 = Handles3D::rotation_handle(3, &mut g, &mut input, Vec3::ZERO, Quat::IDENTITY);
    assert!(r1.changed);
    let expected = Quat::from_rotation_z(15.0_f32.to_radians());
    assert!(r1.value.abs_diff_eq(expected, 2e-2), "rot={:?}", r1.value);
    rot_state.end_frame();
}

#[test]
fn clamped_or_ignored_drags_never_drift_for_free_move_and_rotation_disc() {
    let cam = cam_3d();
    let start_pos = Vec3::new(1.0, 0.0, 0.0);
    let p0 = cam.world_to_screen(start_pos).unwrap();
    let p1 = cam.world_to_screen(Vec3::new(2.0, 0.0, 0.0)).unwrap();
    let p2 = cam.world_to_screen(Vec3::new(3.0, 0.0, 0.0)).unwrap();

    // FreeMove3D: even if caller clamps value to x <= 1.5, dragging to x=3 computes 3.0 (not 1.5 + 1.0 = 2.5).
    let mut g = Gizmos3D::new();
    let mut state = HandleState::default();
    state.begin_frame(p0, true);
    let mut input = HandleInput {
        camera: &cam,
        state: &mut state,
    };
    assert!(Handles3D::free_move(10, &mut g, &mut input, start_pos, Color::WHITE).started);
    state.end_frame();

    state.begin_frame(p1, true);
    let mut input = HandleInput {
        camera: &cam,
        state: &mut state,
    };
    let r1 = Handles3D::free_move(10, &mut g, &mut input, start_pos, Color::WHITE);
    assert!(r1.value.abs_diff_eq(Vec3::new(2.0, 0.0, 0.0), 1e-2));
    state.end_frame();

    // Caller passes clamped 1.5 back on next frame; drag to p2 must still yield 3.0.
    state.begin_frame(p2, true);
    let mut input = HandleInput {
        camera: &cam,
        state: &mut state,
    };
    let r2 = Handles3D::free_move(10, &mut g, &mut input, Vec3::new(1.5, 0.0, 0.0), Color::WHITE);
    assert!(
        r2.value.abs_diff_eq(Vec3::new(3.0, 0.0, 0.0), 1e-2),
        "drifted: {:?}",
        r2.value
    );
    state.end_frame();

    // RotationDisc: even if caller passes clamped/identity rotation on next frame, angle comes from start.
    let ring_r = cam.dp_scale_at(Vec3::ZERO, 78.0);
    let px_a0 = cam.world_to_screen(Vec3::new(ring_r, 0.0, 0.0)).unwrap();
    let px_a1 = cam
        .world_to_screen(Vec3::new(0.3_f32.cos(), 0.3_f32.sin(), 0.0) * ring_r)
        .unwrap();
    let px_a2 = cam
        .world_to_screen(Vec3::new(0.7_f32.cos(), 0.7_f32.sin(), 0.0) * ring_r)
        .unwrap();

    let mut rot_state = HandleState::default();
    rot_state.begin_frame(px_a0, true);
    let mut input = HandleInput {
        camera: &cam,
        state: &mut rot_state,
    };
    assert!(Handles3D::rotation_disc(11, &mut g, &mut input, Vec3::ZERO, Vec3::Z, Quat::IDENTITY, Color::BLUE).started);
    rot_state.end_frame();

    rot_state.begin_frame(px_a1, true);
    let mut input = HandleInput {
        camera: &cam,
        state: &mut rot_state,
    };
    let _ = Handles3D::rotation_disc(11, &mut g, &mut input, Vec3::ZERO, Vec3::Z, Quat::IDENTITY, Color::BLUE);
    rot_state.end_frame();

    rot_state.begin_frame(px_a2, true);
    let mut input = HandleInput {
        camera: &cam,
        state: &mut rot_state,
    };
    let d2 = Handles3D::rotation_disc(11, &mut g, &mut input, Vec3::ZERO, Vec3::Z, Quat::IDENTITY, Color::BLUE);
    assert!(
        d2.value.abs_diff_eq(Quat::from_rotation_z(0.7), 2e-2),
        "rotation disc drifted: {:?}",
        d2.value
    );
    rot_state.end_frame();
}

#[test]
fn overlapping_handles_enforce_single_active_and_button_requires_release_inside() {
    let cam = cam_2d();
    let pos = Vec2::ZERO;
    let at_px = cam.world_to_screen(pos.extend(0.0)).unwrap();
    let off_px = at_px + Vec2::new(150.0, 0.0);

    let mut g2 = Gizmos2D::new();
    let mut state = HandleState::default();

    // Press on handle 1; overlapping handle 2 must NOT become hovered or active.
    state.begin_frame(at_px, true);
    let mut input = HandleInput {
        camera: &cam,
        state: &mut state,
    };
    let h1 = Handles2D::free_move(1, &mut g2, &mut input, pos, Color::RED);
    let h2 = Handles2D::free_move(2, &mut g2, &mut input, pos, Color::BLUE);
    assert!(h1.started);
    assert!(!h2.started);
    assert_eq!(state.active, Some(1));
    assert_eq!(state.hovered, Some(1));
    state.end_frame();

    // Button press inside, drag outside, release outside -> NOT clicked.
    let mut btn_state = HandleState::default();
    btn_state.begin_frame(at_px, true);
    let mut input = HandleInput {
        camera: &cam,
        state: &mut btn_state,
    };
    assert!(!Handles2D::button(
        3,
        &mut g2,
        &mut input,
        pos,
        12.0,
        GizmoMarkerShape::Dot,
        Color::GREEN
    ));
    assert_eq!(btn_state.active, Some(3));
    btn_state.end_frame();

    btn_state.begin_frame(off_px, false);
    let mut input = HandleInput {
        camera: &cam,
        state: &mut btn_state,
    };
    assert!(!Handles2D::button(
        3,
        &mut g2,
        &mut input,
        pos,
        12.0,
        GizmoMarkerShape::Dot,
        Color::GREEN
    ));
    btn_state.end_frame();
    assert_eq!(btn_state.active, None);

    // Button press inside and release inside -> clicked.
    btn_state.begin_frame(at_px, true);
    let mut input = HandleInput {
        camera: &cam,
        state: &mut btn_state,
    };
    assert!(!Handles2D::button(
        3,
        &mut g2,
        &mut input,
        pos,
        12.0,
        GizmoMarkerShape::Dot,
        Color::GREEN
    ));
    btn_state.end_frame();

    btn_state.begin_frame(at_px, false);
    let mut input = HandleInput {
        camera: &cam,
        state: &mut btn_state,
    };
    assert!(Handles2D::button(
        3,
        &mut g2,
        &mut input,
        pos,
        12.0,
        GizmoMarkerShape::Dot,
        Color::GREEN
    ));
    btn_state.end_frame();
}

#[test]
fn declarative_drag_sessions_and_draw_helpers_cover_all_handle_kinds_with_snap() {
    let cam3 = cam_3d();
    let cam2 = cam_2d();
    let snap = GizmoSnapSpec {
        enabled: true,
        move_step: 0.5,
        rotate_rad: 15.0_f32.to_radians(),
        scale_step: 0.25,
    };

    // AxisSlider hit at origin & tip + snapped drag.
    let origin_px = cam3.world_to_screen(Vec3::ZERO).unwrap();
    assert!(hit_test_axis_slider(Vec3::ZERO, Vec3::X, &cam3, origin_px));
    let axis_drag = AxisSliderDrag::begin(Vec3::ZERO, Vec3::X, origin_px, &cam3);
    let drag_px = cam3.world_to_screen(Vec3::new(1.3, 0.0, 0.0)).unwrap();
    let moved = axis_drag.evaluate(drag_px, &cam3, snap);
    assert!((moved.x - 1.5).abs() < 1e-3);

    // FreeMove2D with pixel grid snap vs delta snap.
    let p0_2d = cam2.world_to_screen(Vec3::new(0.1, 0.1, 0.0)).unwrap();
    let p1_2d = cam2.world_to_screen(Vec3::new(0.86, 0.34, 0.0)).unwrap();
    assert!(hit_test_free_move_2d(Vec2::new(0.1, 0.1), 10.0, &cam2, p0_2d));
    let fm2 = FreeMove2DDrag::begin(Vec2::new(0.1, 0.1), p0_2d, &cam2).unwrap();
    let snapped_delta = fm2.evaluate(p1_2d, &cam2, snap, false).unwrap();
    assert!(
        snapped_delta.abs_diff_eq(Vec2::new(1.1, 0.1), 1e-3),
        "delta snap={snapped_delta:?}"
    );
    let snapped_pixel = fm2.evaluate(p1_2d, &cam2, snap, true).unwrap();
    assert!(
        snapped_pixel.abs_diff_eq(Vec2::new(1.0, 0.5), 1e-3),
        "pixel snap={snapped_pixel:?}"
    );

    // FreeMove3D.
    assert!(hit_test_free_move_3d(Vec3::ZERO, 10.0, &cam3, origin_px));
    let fm3 = FreeMove3DDrag::begin(Vec3::ZERO, origin_px, &cam3).unwrap();
    let fm3_val = fm3.evaluate(drag_px, &cam3, snap).unwrap();
    assert!((fm3_val.x - 1.5).abs() < 1e-3);

    // Radius2D and Radius3D.
    let r2_knob = cam2.world_to_screen(Vec3::new(2.0, 0.0, 0.0)).unwrap();
    let r2_drag_px = cam2.world_to_screen(Vec3::new(3.3, 0.0, 0.0)).unwrap();
    assert!(hit_test_radius_2d(Vec2::ZERO, 2.0, &cam2, r2_knob));
    let r2 = Radius2DDrag::begin(Vec2::ZERO, 2.0, r2_knob, &cam2).unwrap();
    assert!((r2.evaluate(r2_drag_px, &cam2, snap).unwrap() - 3.5).abs() < 1e-3);

    let r3_knob = cam3.world_to_screen(Vec3::new(2.0, 0.0, 0.0)).unwrap();
    let r3_drag_px = cam3.world_to_screen(Vec3::new(3.3, 0.0, 0.0)).unwrap();
    assert!(hit_test_radius_3d(Vec3::ZERO, 2.0, Vec3::X, &cam3, r3_knob));
    let r3 = Radius3DDrag::begin(Vec3::ZERO, 2.0, Vec3::X, r3_knob, &cam3);
    assert!((r3.evaluate(r3_drag_px, &cam3, snap) - 3.5).abs() < 1e-3);

    // RotationDisc.
    let disc_r = cam3.dp_scale_at(Vec3::ZERO, 78.0);
    let d0 = cam3.world_to_screen(Vec3::new(disc_r, 0.0, 0.0)).unwrap();
    let d1 = cam3
        .world_to_screen(Vec3::new(20.0_f32.to_radians().cos(), 20.0_f32.to_radians().sin(), 0.0) * disc_r)
        .unwrap();
    assert!(hit_test_rotation_disc(Vec3::ZERO, Vec3::Z, &cam3, d0));
    let rd = RotationDiscDrag::begin(Vec3::ZERO, Vec3::Z, Quat::IDENTITY, d0, &cam3).unwrap();
    let (rq, delta) = rd.evaluate(d1, &cam3, snap).unwrap();
    assert!((delta - 15.0_f32.to_radians()).abs() < 1e-3);
    assert!(rq.abs_diff_eq(Quat::from_rotation_z(15.0_f32.to_radians()), 1e-3));

    // Bounds2D and Bounds3D.
    let rect = Rect::from_min_max(Vec2::new(-1.0, -1.0), Vec2::new(1.0, 1.0));
    let edge_px = cam2.world_to_screen(Vec3::new(1.0, 0.0, 0.0)).unwrap();
    let edge_drag_px = cam2.world_to_screen(Vec3::new(2.3, 0.0, 0.0)).unwrap();
    assert_eq!(hit_test_bounds_2d(rect, &cam2, edge_px), Some(1));
    let b2 = Bounds2DDrag::begin(rect, 1, edge_px, &cam2).unwrap();
    let next_rect = b2.evaluate(edge_drag_px, &cam2, snap, false).unwrap();
    assert!((next_rect.max().x - 2.5).abs() < 1e-3);

    let aabb = Aabb3D::new(Vec3::splat(-1.0), Vec3::splat(1.0));
    let face_px = cam3.world_to_screen(Vec3::new(1.0, 0.0, 0.0)).unwrap();
    let face_drag_px = cam3.world_to_screen(Vec3::new(2.3, 0.0, 0.0)).unwrap();
    assert_eq!(hit_test_bounds_3d(aabb, &cam3, face_px), Some(1));
    let b3 = Bounds3DDrag::begin(aabb, 1, face_px, &cam3);
    let next_aabb = b3.evaluate(face_drag_px, &cam3, snap);
    assert!((next_aabb.max.x - 2.5).abs() < 1e-3);

    // Button hit tests.
    assert!(hit_test_button_2d(
        Vec2::ZERO,
        12.0,
        &cam2,
        cam2.world_to_screen(Vec3::ZERO).unwrap()
    ));
    assert!(hit_test_button_3d(Vec3::ZERO, 12.0, &cam3, origin_px));

    // Draw helpers emit theme-colored primitives without panicking.
    let palette = TransformGizmoPalette::default();
    let visual = HandleVisual::default();
    let mut g3 = Gizmos3D::new();
    draw_position_handle(&mut g3, Vec3::ZERO, Quat::IDENTITY, &cam3, &palette, visual);
    draw_rotation_handle(&mut g3, Vec3::ZERO, Quat::IDENTITY, &cam3, &palette, visual);
    draw_scale_handle(&mut g3, Vec3::ZERO, Quat::IDENTITY, Vec3::ONE, &cam3, &palette, visual);
    draw_axis_slider(&mut g3, Vec3::ZERO, Vec3::X, None, &cam3, &palette, visual);
    draw_free_move_3d(
        &mut g3,
        Vec3::ZERO,
        10.0,
        GizmoMarkerShape::Diamond,
        None,
        &cam3,
        &palette,
        visual,
    );
    draw_radius_3d(&mut g3, Vec3::ZERO, 1.0, Vec3::X, None, &cam3, &palette, visual);
    draw_rotation_disc(&mut g3, Vec3::ZERO, Vec3::Z, None, &cam3, &palette, visual);
    draw_bounds_3d(&mut g3, aabb, None, &cam3, &palette, visual);
    draw_button_3d(
        &mut g3,
        Vec3::ZERO,
        12.0,
        GizmoMarkerShape::Dot,
        None,
        &cam3,
        &palette,
        visual,
    );
    let mut batch3 = GizmoPrimitiveBatch::default();
    g3.collect_into(&GizmoConfigStore::new(), &mut batch3);
    assert!(!batch3.segments.is_empty());
    assert!(!batch3.markers.is_empty());

    let mut g2 = Gizmos2D::new();
    draw_free_move_2d(
        &mut g2,
        Vec2::ZERO,
        8.0,
        GizmoMarkerShape::Square,
        None,
        &cam2,
        &palette,
        visual,
    );
    draw_radius_2d(&mut g2, Vec2::ZERO, 1.0, None, &cam2, &palette, visual);
    draw_bounds_2d(&mut g2, rect, None, &cam2, &palette, visual);
    draw_button_2d(
        &mut g2,
        Vec2::ZERO,
        12.0,
        GizmoMarkerShape::Dot,
        None,
        &cam2,
        &palette,
        visual,
    );
    let mut batch2 = GizmoPrimitiveBatch::default();
    g2.collect_into(&GizmoConfigStore::new(), &mut batch2);
    assert!(!batch2.segments.is_empty());
    assert!(!batch2.markers.is_empty());
    assert!(
        batch2
            .segments
            .iter()
            .all(|seg| crate::unpack_depth_mode_tag(seg.style_flags) == 2),
        "2D handle segments must carry GizmoDepthMode::Overlay"
    );
    assert!(
        batch2
            .markers
            .iter()
            .all(|marker| crate::unpack_depth_mode_tag(marker.style_flags) == 2),
        "2D handle markers must carry GizmoDepthMode::Overlay"
    );

    // Custom gizmo_scale overrides the scale-factor denominator directly.
    let origin = Vec3::ZERO;
    let start = NodePose3D::IDENTITY;
    let start_px = cam2.world_to_screen(origin).unwrap();
    let end_px = cam2.world_to_screen(Vec3::new(1.0, 0.0, 0.0)).unwrap();
    let scale_drag = TransformDrag::begin(
        GizmoTool::Scale,
        TransformGizmoPart::AxisX,
        TransformSpace::Global,
        GizmoSnapSpec::default(),
        false,
        start_px,
        start,
        origin,
        &cam2,
    )
    .unwrap()
    .with_gizmo_scale(2.0);
    let (scaled, _) = scale_drag.evaluate(end_px, &cam2).unwrap();
    assert!((scaled.scale.x - 1.5).abs() < 1e-4, "scaled={:?}", scaled.scale);
}
