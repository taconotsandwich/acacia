use acacia_core::{Color, GizmoTool, NodePose3D, TransformSpace};
use glam::{Quat, Vec2, Vec3};

use crate::{
    GizmoCameraView, GizmoMarkerShape, Gizmos3D, HandleInput, HandleState, Handles3D, TransformGizmoPalette,
    TransformGizmoPart, TransformGizmoState, draw_transform_gizmo_3d, grazing_fade, hit_test_transform_gizmo,
    octant_signs, snap_scalar,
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
    let origin_px = cam.world_to_screen(pose.position).expect("origin visible");
    assert_eq!(
        hit_test_transform_gizmo(pose, GizmoTool::Move, TransformSpace::Global, &cam, origin_px),
        TransformGizmoPart::Uniform
    );

    let scale = cam.dp_scale_at(pose.position, 96.0);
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
            pose: NodePose3D::new(Vec3::new(0.0, 1.0, 0.0), Quat::IDENTITY, Vec3::ONE),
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
    assert!(g.segment_count() > 20);
    assert!(g.triangle_count() > 0);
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
