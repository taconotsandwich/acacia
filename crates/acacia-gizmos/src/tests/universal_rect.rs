use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{GizmoTool, NodePose2D, NodePose3D, Quaternion, TransformSpace, Vector2, Vector3};
use glam::{Affine3A, Quat, Vec2, Vec3};

use crate::handles::TransformDrag;
use crate::{
    GizmoCameraView, GizmoSnapSpec, TransformGizmoPart, hit_test_transform_gizmo, hit_test_transform_gizmo_2d,
    hit_test_transform_gizmo_2d_with_rect, hit_test_transform_gizmo_with_rect,
};

fn cam_3d_front() -> GizmoCameraView {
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

fn cam_3d_oblique() -> GizmoCameraView {
    GizmoCameraView::perspective(
        Vec3::new(4.0, 4.0, 6.0),
        Vec3::ZERO,
        Vec3::Y,
        core::f32::consts::FRAC_PI_4,
        Vec2::new(1000.0, 800.0),
        0.1,
        500.0,
    )
}

fn cam_2d() -> GizmoCameraView {
    GizmoCameraView::orthographic_2d(Vec2::ZERO, 10.0, Vec2::new(800.0, 600.0))
}

fn compose(parent: NodePose3D, local: NodePose3D) -> Affine3A {
    let p = Affine3A::from_scale_rotation_translation(
        parent.scale.to_glam(),
        parent.rotation.to_glam(),
        parent.position.to_glam(),
    );
    let c = Affine3A::from_scale_rotation_translation(
        local.scale.to_glam(),
        local.rotation.to_glam(),
        local.position.to_glam(),
    );
    p * c
}

#[test]
fn universal_3d_ring_rotates_scale_handle_scales_and_arrow_moves() {
    let cam = cam_3d_front();
    let pose = NodePose3D::IDENTITY;
    let scale = cam.dp_scale_at(pose.position.to_glam(), 96.0);

    // 1. Move arrow tip moves along +X without rotating or scaling.
    let arrow_px = cam.world_to_screen(Vec3::X * (scale * 1.15)).unwrap();
    let arrow_part = hit_test_transform_gizmo(pose, GizmoTool::Universal, TransformSpace::Local, &cam, arrow_px);
    assert_eq!(arrow_part, TransformGizmoPart::AxisX);
    let move_drag = TransformDrag::begin(
        GizmoTool::Universal,
        arrow_part,
        TransformSpace::Local,
        GizmoSnapSpec::default(),
        false,
        arrow_px,
        pose,
        pose.position.to_glam(),
        &cam,
    )
    .unwrap();
    let arrow_end = cam.world_to_screen(Vec3::X * (scale * 1.15 + 1.5)).unwrap();
    let (moved, _) = move_drag.evaluate(arrow_end, &cam).unwrap();
    assert!((moved.position.x - 1.5).abs() < 1e-2, "{moved:?}");
    assert!(moved.rotation.to_glam().abs_diff_eq(Quat::IDENTITY, 1e-4));
    assert!(moved.scale.to_glam().abs_diff_eq(Vec3::ONE, 1e-4));

    // 2. Z rotation ring (diagonal 45 deg, away from X/Y arrows) rotates about Z.
    let ring_r = scale * 0.78;
    let a0 = core::f32::consts::FRAC_PI_4;
    let a1 = a0 + 0.5;
    let ring_start = cam
        .world_to_screen(Vec3::new(a0.cos(), a0.sin(), 0.0) * ring_r)
        .unwrap();
    let ring_end = cam
        .world_to_screen(Vec3::new(a1.cos(), a1.sin(), 0.0) * ring_r)
        .unwrap();
    let ring_part = hit_test_transform_gizmo(pose, GizmoTool::Universal, TransformSpace::Local, &cam, ring_start);
    assert_eq!(ring_part, TransformGizmoPart::RotateZ);
    let rot_drag = TransformDrag::begin(
        GizmoTool::Universal,
        ring_part,
        TransformSpace::Local,
        GizmoSnapSpec::default(),
        false,
        ring_start,
        pose,
        pose.position.to_glam(),
        &cam,
    )
    .unwrap();
    let (rotated, delta_angle) = rot_drag.evaluate(ring_end, &cam).unwrap();
    assert!(
        (delta_angle - 0.5).abs() < 0.05 && rotated.rotation.to_glam().abs_diff_eq(Quat::from_rotation_z(0.5), 0.05),
        "expected Z rotation in Universal, got pose={rotated:?} angle={delta_angle} part={ring_part:?}"
    );
    assert!(rotated.position.to_glam().abs_diff_eq(Vec3::ZERO, 1e-4));

    // 3. Scale box at 0.82 * len along +X scales X without translating.
    let box_world = Vec3::X * (scale * 1.15 * 0.82);
    let box_start = cam.world_to_screen(box_world).unwrap();
    let box_end = cam.world_to_screen(box_world + Vec3::X * scale).unwrap();
    let box_part = hit_test_transform_gizmo(pose, GizmoTool::Universal, TransformSpace::Local, &cam, box_start);
    assert_eq!(box_part, TransformGizmoPart::ScaleX);
    let scale_drag = TransformDrag::begin(
        GizmoTool::Universal,
        box_part,
        TransformSpace::Local,
        GizmoSnapSpec::default(),
        false,
        box_start,
        pose,
        pose.position.to_glam(),
        &cam,
    )
    .unwrap();
    let (scaled, _) = scale_drag.evaluate(box_end, &cam).unwrap();
    assert!(
        scaled.scale.x > 1.5 && scaled.position.to_glam().abs_diff_eq(Vec3::ZERO, 1e-4),
        "expected X scale in Universal, got pose={scaled:?} part={box_part:?}"
    );
}

#[test]
fn universal_2d_ring_rotates_and_arrows_move() {
    let cam = cam_2d();
    let pose2 = NodePose2D::new(Vector2::ZERO, 0.0, Vector2::ONE);
    let pose3 = NodePose3D::IDENTITY;
    let scale = cam.dp_scale_at(Vec3::ZERO, 84.0);
    let ring_r = scale * 0.72;
    let a0 = core::f32::consts::FRAC_PI_4;
    let a1 = a0 + 0.6;
    let start_px = cam
        .world_to_screen(Vec3::new(a0.cos(), a0.sin(), 0.0) * ring_r)
        .unwrap();
    let end_px = cam
        .world_to_screen(Vec3::new(a1.cos(), a1.sin(), 0.0) * ring_r)
        .unwrap();
    let part = hit_test_transform_gizmo_2d(pose2, GizmoTool::Universal, TransformSpace::Local, &cam, start_px);
    assert_eq!(part, TransformGizmoPart::RotateZ);
    let drag = TransformDrag::begin(
        GizmoTool::Universal,
        part,
        TransformSpace::Local,
        GizmoSnapSpec::default(),
        false,
        start_px,
        pose3,
        Vec3::ZERO,
        &cam,
    )
    .unwrap();
    let (rotated, delta) = drag.evaluate(end_px, &cam).unwrap();
    assert!(
        (delta - 0.6).abs() < 0.05 && rotated.rotation.to_glam().abs_diff_eq(Quat::from_rotation_z(0.6), 0.05),
        "expected 2D Z rotation in Universal, got pose={rotated:?} delta={delta} part={part:?}"
    );
    assert!(rotated.position.to_glam().abs_diff_eq(Vec3::ZERO, 1e-4));
}

#[test]
fn rect_3d_and_2d_hit_test_corners_edges_and_center() {
    let cam3 = cam_3d_oblique();
    let pose3 = NodePose3D::IDENTITY;
    let half3 = (cam3.dp_scale_at(Vec3::ZERO, 96.0) * 0.85).max(0.25);
    let corner_px = cam3.world_to_screen(Vec3::new(half3, half3, 0.0)).unwrap();
    let edge_px = cam3.world_to_screen(Vec3::new(half3, 0.0, 0.0)).unwrap();
    let center_px = cam3.world_to_screen(Vec3::ZERO).unwrap();

    assert_eq!(
        hit_test_transform_gizmo(pose3, GizmoTool::Rect, TransformSpace::Local, &cam3, corner_px),
        TransformGizmoPart::RectCorner(2)
    );
    assert_eq!(
        hit_test_transform_gizmo(pose3, GizmoTool::Rect, TransformSpace::Local, &cam3, edge_px),
        TransformGizmoPart::RectEdge(1)
    );
    assert_eq!(
        hit_test_transform_gizmo(pose3, GizmoTool::Rect, TransformSpace::Local, &cam3, center_px),
        TransformGizmoPart::RectCenter
    );

    // Explicit bounds in 3D place corners and edges on those bounds.
    let explicit_corner = cam3.world_to_screen(Vec3::new(-2.0, 1.5, 0.0)).unwrap();
    assert_eq!(
        hit_test_transform_gizmo_with_rect(
            pose3,
            GizmoTool::Rect,
            TransformSpace::Local,
            Some(Vec2::new(4.0, 3.0)),
            Vec2::ZERO,
            &cam3,
            explicit_corner,
        ),
        TransformGizmoPart::RectCorner(3)
    );

    let cam2 = cam_2d();
    let pose2 = NodePose2D::new(Vector2::ZERO, 0.0, Vector2::ONE);
    let half2 = cam2.dp_scale_at(Vec3::ZERO, 84.0) * 0.7;
    let corner2_px = cam2.world_to_screen(Vec3::new(-half2, -half2, 0.0)).unwrap();
    let edge2_px = cam2.world_to_screen(Vec3::new(0.0, half2, 0.0)).unwrap();
    let center2_px = cam2.world_to_screen(Vec3::ZERO).unwrap();

    assert_eq!(
        hit_test_transform_gizmo_2d(pose2, GizmoTool::Rect, TransformSpace::Local, &cam2, corner2_px),
        TransformGizmoPart::RectCorner(0)
    );
    assert_eq!(
        hit_test_transform_gizmo_2d(pose2, GizmoTool::Rect, TransformSpace::Local, &cam2, edge2_px),
        TransformGizmoPart::RectEdge(2)
    );
    assert_eq!(
        hit_test_transform_gizmo_2d(pose2, GizmoTool::Rect, TransformSpace::Local, &cam2, center2_px),
        TransformGizmoPart::RectCenter
    );

    // Explicit bounds with offset pivot in 2D.
    let offset_edge = cam2.world_to_screen(Vec3::new(3.0, 0.5, 0.0)).unwrap();
    assert_eq!(
        hit_test_transform_gizmo_2d_with_rect(
            pose2,
            GizmoTool::Rect,
            TransformSpace::Local,
            Some(Vec2::new(2.0, 1.0)),
            Vec2::new(2.0, 0.5),
            &cam2,
            offset_edge,
        ),
        TransformGizmoPart::RectEdge(1)
    );
}

#[test]
fn rect_edge_drag_resizes_and_keeps_opposite_edge_fixed() {
    let cam = cam_2d();
    let pose = NodePose3D::IDENTITY;
    let half = cam.dp_scale_at(Vec3::ZERO, 84.0) * 0.7;
    let width = 2.0 * half;
    let right_start = cam.world_to_screen(Vec3::new(half, 0.0, 0.0)).unwrap();
    let right_end = cam.world_to_screen(Vec3::new(half + width, 0.0, 0.0)).unwrap();

    let drag = TransformDrag::begin(
        GizmoTool::Rect,
        TransformGizmoPart::RectEdge(1),
        TransformSpace::Local,
        GizmoSnapSpec::default(),
        false,
        right_start,
        pose,
        Vec3::ZERO,
        &cam,
    )
    .unwrap();
    let (resized, _) = drag.evaluate(right_end, &cam).unwrap();
    assert!(
        (resized.scale.x - 2.0).abs() < 1e-2,
        "expected scale.x ~= 2.0, got {:?}",
        resized.scale
    );
    assert!((resized.scale.y - 1.0).abs() < 1e-4);
    assert!(
        (resized.position.x - half).abs() < 1e-2,
        "expected position.x ~= {half}, got {:?}",
        resized.position
    );
    let new_left_edge = resized.position.x - half * resized.scale.x;
    assert!(
        (new_left_edge - (-half)).abs() < 1e-2,
        "left edge moved: {new_left_edge}"
    );
}

#[test]
fn rect_corner_drag_keeps_opposite_corner_fixed_for_rotated_object() {
    let cam = cam_2d();
    let angle = 35.0_f32.to_radians();
    let rot = Quat::from_rotation_z(angle);
    let start = NodePose3D::new(
        Vector3::new(0.5, -0.3, 0.0),
        rot.to_script(),
        Vector3::new(1.5, 2.0, 1.0),
    );
    let base_half = Vec2::new(0.5, 0.5);
    let rect_size = Vec2::new(2.0 * base_half.x * start.scale.x, 2.0 * base_half.y * start.scale.y);
    let u = rot * Vec3::X;
    let v = rot * Vec3::Y;

    let before_affine = compose(NodePose3D::IDENTITY, start);
    let opp_before = before_affine.transform_point3(Vec3::new(-base_half.x, -base_half.y, 0.0));
    let top_right_before = before_affine.transform_point3(Vec3::new(base_half.x, base_half.y, 0.0));
    let target = top_right_before + u * 1.0 + v * 0.6;

    let start_px = cam.world_to_screen(top_right_before).unwrap();
    let end_px = cam.world_to_screen(target).unwrap();
    let part = hit_test_transform_gizmo_2d_with_rect(
        NodePose2D::new(
            start.position.to_glam().truncate().to_script(),
            angle,
            start.scale.to_glam().truncate().to_script(),
        ),
        GizmoTool::Rect,
        TransformSpace::Local,
        Some(rect_size),
        Vec2::ZERO,
        &cam,
        start_px,
    );
    assert_eq!(part, TransformGizmoPart::RectCorner(2));

    let drag = TransformDrag::begin_in_world(
        GizmoTool::Rect,
        part,
        TransformSpace::Local,
        GizmoSnapSpec::default(),
        false,
        start_px,
        start,
        start.position.to_glam(),
        rot,
        NodePose3D::IDENTITY,
        Some(rect_size),
        Vec2::ZERO,
        &cam,
    )
    .unwrap();
    let (next, _) = drag.evaluate(end_px, &cam).unwrap();
    let after_affine = compose(NodePose3D::IDENTITY, next);
    let opp_after = after_affine.transform_point3(Vec3::new(-base_half.x, -base_half.y, 0.0));
    let top_right_after = after_affine.transform_point3(Vec3::new(base_half.x, base_half.y, 0.0));

    assert!(
        opp_after.abs_diff_eq(opp_before, 1e-3),
        "opposite corner drifted: before={opp_before:?} after={opp_after:?}"
    );
    assert!(
        top_right_after.abs_diff_eq(target, 1e-3),
        "dragged corner missed target: expected={target:?} got={top_right_after:?}"
    );
}

#[test]
fn rect_keeps_opposite_corner_fixed_under_rotated_scaled_and_mirrored_parents() {
    let cam = cam_2d();
    let base_half = Vec2::new(0.5, 0.5);

    let cases = [
        // Translated + rotated + uniformly scaled parent, rotated child.
        (
            NodePose3D::new(
                Vector3::new(1.0, -0.5, 0.0),
                Quat::from_rotation_z(40.0_f32.to_radians()).to_script(),
                Vector3::new(2.0, 2.0, 1.0),
            ),
            NodePose3D::new(
                Vector3::new(0.3, 0.2, 0.0),
                Quat::from_rotation_z(25.0_f32.to_radians()).to_script(),
                Vector3::new(1.0, 1.5, 1.0),
            ),
        ),
        // Non-uniformly scaled parent with axis-aligned child.
        (
            NodePose3D::new(
                Vector3::new(-0.5, 0.4, 0.0),
                Quaternion::IDENTITY,
                Vector3::new(2.0, 3.0, 1.0),
            ),
            NodePose3D::new(
                Vector3::new(0.25, -0.1, 0.0),
                Quaternion::IDENTITY,
                Vector3::new(1.0, 0.5, 1.0),
            ),
        ),
        // Mirrored parent (negative X scale).
        (
            NodePose3D::new(
                Vector3::new(0.4, 0.2, 0.0),
                Quaternion::IDENTITY,
                Vector3::new(-2.0, 1.5, 1.0),
            ),
            NodePose3D::new(
                Vector3::new(0.2, -0.1, 0.0),
                Quaternion::IDENTITY,
                Vector3::new(1.0, 1.0, 1.0),
            ),
        ),
    ];

    for (idx, (parent, local)) in cases.into_iter().enumerate() {
        let before = compose(parent, local);
        let world_origin = Vec3::from(before.translation);
        let x_vec = Vec3::from(before.matrix3.x_axis);
        let y_vec = Vec3::from(before.matrix3.y_axis);
        let u = x_vec.normalize();
        let v = y_vec.normalize();
        // Match the decomposed world rotation of the positive-handed frame:
        // if x_vec is flipped by a mirrored parent, flip u to keep right-handed XY.
        let (u_world, world_rot, opp_sign_x, drag_sign_x) = if u.cross(v).z < 0.0 {
            (-u, Quat::from_rotation_z((-u).y.atan2((-u).x)), 1.0_f32, -1.0_f32)
        } else {
            (u, Quat::from_rotation_z(u.y.atan2(u.x)), -1.0_f32, 1.0_f32)
        };
        let rect_size = Vec2::new(2.0 * base_half.x * x_vec.length(), 2.0 * base_half.y * y_vec.length());
        let drag_corner_before = before.transform_point3(Vec3::new(drag_sign_x * base_half.x, base_half.y, 0.0));
        let opp_corner_before = before.transform_point3(Vec3::new(opp_sign_x * base_half.x, -base_half.y, 0.0));
        let target = drag_corner_before + u_world * 0.8 + v * 0.5;

        let start_px = cam.world_to_screen(drag_corner_before).unwrap();
        let end_px = cam.world_to_screen(target).unwrap();
        let drag = TransformDrag::begin_in_world(
            GizmoTool::Rect,
            TransformGizmoPart::RectCorner(2),
            TransformSpace::Local,
            GizmoSnapSpec::default(),
            false,
            start_px,
            local,
            world_origin,
            world_rot,
            parent,
            Some(rect_size),
            Vec2::ZERO,
            &cam,
        )
        .unwrap();
        let (next_local, _) = drag.evaluate(end_px, &cam).unwrap();
        let after = compose(parent, next_local);
        let opp_corner_after = after.transform_point3(Vec3::new(opp_sign_x * base_half.x, -base_half.y, 0.0));
        let drag_corner_after = after.transform_point3(Vec3::new(drag_sign_x * base_half.x, base_half.y, 0.0));

        assert!(
            opp_corner_after.abs_diff_eq(opp_corner_before, 1e-3),
            "case {idx}: opposite corner moved: before={opp_corner_before:?} after={opp_corner_after:?}"
        );
        assert!(
            drag_corner_after.abs_diff_eq(target, 1e-3),
            "case {idx}: dragged corner missed target: expected={target:?} got={drag_corner_after:?}"
        );
    }
}

#[test]
fn rect_preserves_mirror_sign_and_clamps_when_dragged_past_opposite_edge() {
    let cam = cam_2d();
    // Mirrored node: negative X and negative Y scale, unit base bounds [-0.5, 0.5].
    let start = NodePose3D::new(Vector3::ZERO, Quaternion::IDENTITY, Vector3::new(-2.0, -3.0, 1.0));
    let rect_size = Vec2::new(2.0, 3.0);

    // Drag right edge (+X at x = +1.0) outward to x = +2.0: width grows 2 -> 3, scale.x -2 -> -3.
    let start_px = cam.world_to_screen(Vec3::new(1.0, 0.0, 0.0)).unwrap();
    let grow_px = cam.world_to_screen(Vec3::new(2.0, 0.0, 0.0)).unwrap();
    let drag = TransformDrag::begin_in_world(
        GizmoTool::Rect,
        TransformGizmoPart::RectEdge(1),
        TransformSpace::Local,
        GizmoSnapSpec::default(),
        false,
        start_px,
        start,
        start.position.to_glam(),
        Quat::IDENTITY,
        NodePose3D::IDENTITY,
        Some(rect_size),
        Vec2::ZERO,
        &cam,
    )
    .unwrap();
    let (grown, _) = drag.evaluate(grow_px, &cam).unwrap();
    assert!((grown.scale.x - (-3.0)).abs() < 1e-3, "mirror lost: {:?}", grown.scale);
    assert!((grown.scale.y - (-3.0)).abs() < 1e-4);
    assert!((grown.position.x - 0.5).abs() < 1e-3, "{:?}", grown.position);
    // Left edge stays at -1.0: center 0.5 - 0.5 * |-3.0| = -1.0.
    assert!((grown.position.x - 0.5 * grown.scale.x.abs() - (-1.0)).abs() < 1e-3);

    // Drag right edge FAR past the opposite (-X = -1.0) edge to x = -5.0:
    // scale magnitude clamps at MIN_EXTENT (0.01) keeping negative sign, and left edge stays at -1.0.
    let past_px = cam.world_to_screen(Vec3::new(-5.0, 0.0, 0.0)).unwrap();
    let (clamped, _) = drag.evaluate(past_px, &cam).unwrap();
    assert!(
        (clamped.scale.x - (-0.01)).abs() < 1e-5,
        "expected mirrored clamp -0.01, got {:?}",
        clamped.scale
    );
    let clamped_left = clamped.position.x - 0.5 * clamped.scale.x.abs();
    let clamped_right = clamped.position.x + 0.5 * clamped.scale.x.abs();
    assert!((clamped_left - (-1.0)).abs() < 1e-3, "left moved: {clamped_left}");
    assert!(
        clamped_right > clamped_left,
        "right must not cross left: {clamped_left} vs {clamped_right}"
    );

    // Same past-opposite clamp on a positive-scale node stays +0.01 without flipping negative.
    let pos_start = NodePose3D::new(Vector3::ZERO, Quaternion::IDENTITY, Vector3::new(2.0, 2.0, 1.0));
    let pos_drag = TransformDrag::begin_in_world(
        GizmoTool::Rect,
        TransformGizmoPart::RectEdge(1),
        TransformSpace::Local,
        GizmoSnapSpec::default(),
        false,
        start_px,
        pos_start,
        pos_start.position.to_glam(),
        Quat::IDENTITY,
        NodePose3D::IDENTITY,
        Some(Vec2::new(2.0, 2.0)),
        Vec2::ZERO,
        &cam,
    )
    .unwrap();
    let (pos_clamped, _) = pos_drag.evaluate(past_px, &cam).unwrap();
    assert!((pos_clamped.scale.x - 0.01).abs() < 1e-5, "{:?}", pos_clamped.scale);
    assert!(((pos_clamped.position.x - 0.5 * pos_clamped.scale.x) - (-1.0)).abs() < 1e-3);
}

#[test]
fn rect_honors_grid_snap_2d_pixel_snap_and_center_move() {
    let cam = cam_2d();
    // 1. Grid snap (move_step = 0.5): dragging right edge from 1.0 to 1.72 snaps delta +0.72 -> +0.5.
    let start = NodePose3D::new(Vector3::ZERO, Quaternion::IDENTITY, Vector3::new(2.0, 2.0, 1.0));
    let snap = GizmoSnapSpec {
        enabled: true,
        move_step: 0.5,
        ..GizmoSnapSpec::default()
    };
    let start_px = cam.world_to_screen(Vec3::new(1.0, 0.0, 0.0)).unwrap();
    let drag_px = cam.world_to_screen(Vec3::new(1.72, 0.0, 0.0)).unwrap();
    let drag = TransformDrag::begin_in_world(
        GizmoTool::Rect,
        TransformGizmoPart::RectEdge(1),
        TransformSpace::Local,
        snap,
        false,
        start_px,
        start,
        start.position.to_glam(),
        Quat::IDENTITY,
        NodePose3D::IDENTITY,
        Some(Vec2::new(2.0, 2.0)),
        Vec2::ZERO,
        &cam,
    )
    .unwrap();
    let (snapped, _) = drag.evaluate(drag_px, &cam).unwrap();
    let new_right = snapped.position.x + 0.5 * snapped.scale.x;
    let new_left = snapped.position.x - 0.5 * snapped.scale.x;
    assert!((new_right - 1.5).abs() < 1e-3, "snapped right={new_right}");
    assert!((new_left - (-1.0)).abs() < 1e-3, "opposite left={new_left}");

    // 2. 2D 1/PPU pixel snap (step = 0.125): off-grid right edge at 1.03 dragged to 1.40 lands on 1.375.
    let off_start = NodePose3D::new(
        Vector3::new(0.03, 0.0, 0.0),
        Quaternion::IDENTITY,
        Vector3::new(2.0, 2.0, 1.0),
    );
    let pixel_snap = GizmoSnapSpec {
        enabled: true,
        move_step: 0.125,
        ..GizmoSnapSpec::default()
    };
    let p_start = cam.world_to_screen(Vec3::new(1.03, 0.0, 0.0)).unwrap();
    let p_end = cam.world_to_screen(Vec3::new(1.40, 0.0, 0.0)).unwrap();
    let p_drag = TransformDrag::begin_in_world(
        GizmoTool::Rect,
        TransformGizmoPart::RectEdge(1),
        TransformSpace::Local,
        pixel_snap,
        true,
        p_start,
        off_start,
        off_start.position.to_glam(),
        Quat::IDENTITY,
        NodePose3D::IDENTITY,
        Some(Vec2::new(2.0, 2.0)),
        Vec2::ZERO,
        &cam,
    )
    .unwrap();
    let (px_snapped, _) = p_drag.evaluate(p_end, &cam).unwrap();
    let px_right = px_snapped.position.x + 0.5 * px_snapped.scale.x;
    let px_left = px_snapped.position.x - 0.5 * px_snapped.scale.x;
    assert!((px_right - 1.375).abs() < 1e-3, "pixel-snapped right={px_right}");
    assert!((px_left - (-0.97)).abs() < 1e-3, "opposite left={px_left}");

    // 3. RectCenter translates in the rect plane without changing scale or rotation.
    let c_start = cam.world_to_screen(Vec3::ZERO).unwrap();
    let c_end = cam.world_to_screen(Vec3::new(1.2, -0.7, 0.0)).unwrap();
    let c_drag = TransformDrag::begin_in_world(
        GizmoTool::Rect,
        TransformGizmoPart::RectCenter,
        TransformSpace::Local,
        snap,
        false,
        c_start,
        start,
        start.position.to_glam(),
        Quat::IDENTITY,
        NodePose3D::IDENTITY,
        Some(Vec2::new(2.0, 2.0)),
        Vec2::ZERO,
        &cam,
    )
    .unwrap();
    let (moved, _) = c_drag.evaluate(c_end, &cam).unwrap();
    assert!(
        moved.position.to_glam().abs_diff_eq(Vec3::new(1.0, -0.5, 0.0), 1e-3),
        "{moved:?}"
    );
    assert_eq!(moved.scale, start.scale);
    assert_eq!(moved.rotation, start.rotation);
}
