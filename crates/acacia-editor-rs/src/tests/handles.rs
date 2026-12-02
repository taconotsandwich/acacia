use glam::camera::rh::{proj::directx::perspective, view::look_at_mat4};
use glam::{Mat4, Vec2, Vec3};

use crate::{
    EditorHandles, HandleChange, ToolDrawContext, ToolModifiers, ToolPointerButton, ToolPointerEvent, ToolPointerPhase,
};

fn test_view() -> (Mat4, Vec2) {
    let view = look_at_mat4(Vec3::new(0.0, 0.0, 6.0), Vec3::ZERO, Vec3::Y);
    let proj = perspective(core::f32::consts::FRAC_PI_3, 800.0 / 600.0, 0.1, 100.0);
    (proj * view, Vec2::new(800.0, 600.0))
}

fn screen_and_ray(vp: Mat4, vs: Vec2, world: Vec3) -> ([f32; 2], [f32; 3], [f32; 3]) {
    let clip = vp * world.extend(1.0);
    let ndc = clip.truncate() / clip.w;
    let px = [(ndc.x + 1.0) * 0.5 * vs.x, (1.0 - ndc.y) * 0.5 * vs.y];
    let inv = vp.inverse();
    let near = inv.project_point3(Vec3::new(ndc.x, ndc.y, 0.0));
    let far = inv.project_point3(Vec3::new(ndc.x, ndc.y, 1.0));
    let dir = (far - near).normalize();
    (px, near.to_array(), dir.to_array())
}

fn pointer_at(phase: ToolPointerPhase, vp: Mat4, vs: Vec2, world: Vec3) -> ToolPointerEvent {
    let (position, ray_origin, ray_direction) = screen_and_ray(vp, vs, world);
    ToolPointerEvent {
        phase,
        button: ToolPointerButton::Primary,
        modifiers: ToolModifiers::default(),
        position,
        ray_origin,
        ray_direction,
        view_projection: vp.to_cols_array(),
        view_size: vs.to_array(),
    }
}

#[test]
fn position_handle_drags_along_x_and_draws() {
    let (vp, vs) = test_view();
    let mut handles = EditorHandles::new();
    let mut pos = [0.0, 0.0, 0.0];
    let rot = [0.0, 0.0, 0.0, 1.0];
    let scale = (Vec3::X * 0.3).x;
    let down = pointer_at(ToolPointerPhase::Down, vp, vs, Vec3::new(scale, 0.0, 0.0));
    let mut ctx = ToolDrawContext::new(&serde_json::json!({
        "viewProjection": vp.to_cols_array(),
        "size": vs.to_array(),
    }))
    .unwrap();

    let start = handles.position_handle(1, &mut pos, rot, Some(&down), Some(&mut ctx));
    assert_eq!(start.change, HandleChange::Started);
    assert!(start.active);

    let drag = pointer_at(ToolPointerPhase::Drag, vp, vs, Vec3::new(scale + 1.25, 0.4, 0.0));
    let moved = handles.position_handle(1, &mut pos, rot, Some(&drag), None);
    assert!(moved.changed());
    assert!((pos[0] - 1.25).abs() < 1e-2, "got {pos:?}");
    assert!(pos[1].abs() < 1e-5);
    assert!(ctx.finish().as_array().unwrap().len() >= 6);
}

#[test]
fn slider_radius_and_button_handles_interact_accurately() {
    let (vp, vs) = test_view();
    let mut handles = EditorHandles::new();

    let mut radius = 1.0;
    let down = pointer_at(ToolPointerPhase::Down, vp, vs, Vec3::new(1.0, 0.0, 0.0));
    assert_eq!(
        handles
            .radius_handle(2, [0.0; 3], [0.0, 0.0, 1.0], &mut radius, Some(&down), None)
            .change,
        HandleChange::Started
    );
    let drag = pointer_at(ToolPointerPhase::Drag, vp, vs, Vec3::new(2.5, 0.0, 0.0));
    handles.radius_handle(2, [0.0; 3], [0.0, 0.0, 1.0], &mut radius, Some(&drag), None);
    assert!((radius - 2.5).abs() < 1e-2);
    let up = pointer_at(ToolPointerPhase::Up, vp, vs, Vec3::new(2.5, 0.0, 0.0));
    handles.radius_handle(2, [0.0; 3], [0.0, 0.0, 1.0], &mut radius, Some(&up), None);

    let btn_down = pointer_at(ToolPointerPhase::Down, vp, vs, Vec3::ZERO);
    assert!(handles.button(3, [0.0; 3], 14.0, Some(&btn_down), None));
}
