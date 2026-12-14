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

#[test]
fn rotation_scale_and_radius_handles_check_draw_geometry_and_hot_states() {
    use acacia_editor_protocol::viewport::ToolShape;

    let view = look_at_mat4(Vec3::new(0.0, 0.0, 12.0), Vec3::ZERO, Vec3::Y);
    let proj = perspective(core::f32::consts::FRAC_PI_3, 800.0 / 600.0, 0.1, 100.0);
    let (vp, vs) = (proj * view, Vec2::new(800.0, 600.0));
    let mut handles = EditorHandles::new();

    let mut pos = [0.0, 0.0, 0.0];
    let rot = [0.0, 0.0, 0.0, 1.0];
    let mut pos_ctx = ToolDrawContext::new(&serde_json::json!({
        "viewProjection": vp.to_cols_array(),
        "size": vs.to_array(),
    }))
    .unwrap();
    handles.position_handle(10, &mut pos, rot, None, Some(&mut pos_ctx));
    let expected_scale = pos_ctx.pixels_to_world([0.0, 0.0, 0.0]).unwrap() * 84.0;
    let ring_r = pos_ctx.pixels_to_world([0.0, 0.0, 0.0]).unwrap() * 78.0;
    let scale_drag_x = pos_ctx.pixels_to_world([0.0; 3]).unwrap() * 42.0;
    let pos_shapes: Vec<ToolShape> = serde_json::from_value(pos_ctx.finish()).unwrap();
    assert!(
        expected_scale > 1.5,
        "scale {expected_scale} must stay well away from 1.0"
    );
    let first_disc = pos_shapes
        .iter()
        .find_map(|s| match s {
            ToolShape::ScreenDisc { at, .. } => Some(*at),
            _ => None,
        })
        .unwrap();
    assert!(
        (first_disc[0] - expected_scale).abs() < 1e-3,
        "disc {first_disc:?} expected {expected_scale}"
    );
    let first_line_to = pos_shapes
        .iter()
        .find_map(|s| match s {
            ToolShape::Line { to, .. } => Some(*to),
            _ => None,
        })
        .unwrap();
    assert!((first_line_to[0] - expected_scale).abs() < 1e-3);

    let mut rot_val = [0.0, 0.0, 0.0, 1.0];
    let unhovered = handles.rotation_handle(20, [0.0; 3], &mut rot_val, None, None);
    assert!(!unhovered.hot);
    assert!(ring_r > 1.5);
    let hover_pos = pointer_at(ToolPointerPhase::Move, vp, vs, Vec3::new(ring_r, 0.0, 0.0));
    assert!(
        handles
            .rotation_handle(20, [0.0; 3], &mut rot_val, Some(&hover_pos), None)
            .hot
    );
    assert!(!handles.rotation_handle(99, [0.0; 3], &mut rot_val, None, None).hot);
    let hover_neg = pointer_at(ToolPointerPhase::Move, vp, vs, Vec3::new(-ring_r, 0.0, 0.0));
    assert!(
        handles
            .rotation_handle(20, [0.0; 3], &mut rot_val, Some(&hover_neg), None)
            .hot
    );

    let (x_u, x_v) = Vec3::X.any_orthonormal_pair();
    let seg_angle = core::f32::consts::TAU / 32.0;
    let x_seg0_mid = (x_u + (x_u * seg_angle.cos() + x_v * seg_angle.sin())) * (0.5 * ring_r);
    let hover_x0 = pointer_at(ToolPointerPhase::Move, vp, vs, x_seg0_mid);
    let mut rot_handles = EditorHandles::new();
    assert!(
        rot_handles
            .rotation_handle(21, [0.0; 3], &mut rot_val, Some(&hover_x0), None)
            .hot
    );

    let tilted_view = look_at_mat4(Vec3::new(6.0, 6.0, 10.0), Vec3::ZERO, Vec3::Y);
    let tilted_vp = proj * tilted_view;
    let tilted_ctx = ToolDrawContext::new(&serde_json::json!({
        "viewProjection": tilted_vp.to_cols_array(),
        "size": vs.to_array(),
    }))
    .unwrap();
    let tilted_ring_r = tilted_ctx.pixels_to_world([0.0; 3]).unwrap() * 78.0;
    let (z_u, z_v) = Vec3::Z.any_orthonormal_pair();
    let mutated_mid = ((z_u / tilted_ring_r) + (z_u * seg_angle.cos() + z_v * seg_angle.sin()) * tilted_ring_r) * 0.5;
    let interior_hover = pointer_at(ToolPointerPhase::Move, tilted_vp, vs, mutated_mid);
    let mut interior_handles = EditorHandles::new();
    let mut id_rot = [0.0, 0.0, 0.0, 1.0];
    assert!(
        !interior_handles
            .rotation_handle(23, [0.0; 3], &mut id_rot, Some(&interior_hover), None)
            .hot
    );

    let mut z_rot_handles = EditorHandles::new();
    let hover_z = pointer_at(
        ToolPointerPhase::Move,
        vp,
        vs,
        Vec3::new(ring_r * 0.6, ring_r * 0.8, 0.0),
    );
    let mut rot_ctx = ToolDrawContext::new(&serde_json::json!({
        "viewProjection": vp.to_cols_array(),
        "size": vs.to_array(),
    }))
    .unwrap();
    assert!(
        z_rot_handles
            .rotation_handle(22, [0.0; 3], &mut rot_val, Some(&hover_z), Some(&mut rot_ctx))
            .hot
    );
    let rot_shapes: Vec<ToolShape> = serde_json::from_value(rot_ctx.finish()).unwrap();
    let disc_colors: Vec<[f32; 4]> = rot_shapes
        .iter()
        .filter_map(|s| match s {
            ToolShape::WireDisc { color, .. } => Some(*color),
            _ => None,
        })
        .collect();
    assert_eq!(disc_colors.len(), 3);
    assert_eq!(disc_colors[2], crate::handles::AXIS_HOVER_COLORS[2]);
    assert_eq!(disc_colors[1], crate::handles::AXIS_COLORS[1]);

    let rot_down = pointer_at(
        ToolPointerPhase::Down,
        vp,
        vs,
        Vec3::new(ring_r * 0.6, ring_r * 0.8, 0.0),
    );
    assert!(
        z_rot_handles
            .rotation_handle(22, [0.0; 3], &mut rot_val, Some(&rot_down), None)
            .active
    );
    let rot_drag = pointer_at(
        ToolPointerPhase::Drag,
        vp,
        vs,
        Vec3::new(-ring_r * 0.6, ring_r * 0.8, 0.0),
    );
    z_rot_handles.rotation_handle(22, [0.0; 3], &mut rot_val, Some(&rot_drag), None);
    assert!(rot_val[2].abs() > 0.2, "expected Z rotation change, got {rot_val:?}");

    let mut scale_val = [1.0, 1.0, 1.0];
    let axis_down = pointer_at(ToolPointerPhase::Down, vp, vs, Vec3::new(scale_drag_x, 0.0, 0.0));
    assert!(
        handles
            .scale_handle(30, [0.0; 3], rot, &mut scale_val, Some(&axis_down), None)
            .active
    );
    let mut scale_ctx = ToolDrawContext::new(&serde_json::json!({
        "viewProjection": vp.to_cols_array(),
        "size": vs.to_array(),
    }))
    .unwrap();
    let active_only = handles.scale_handle(30, [0.0; 3], rot, &mut scale_val, None, Some(&mut scale_ctx));
    assert!(active_only.active);
    assert!(
        !handles
            .scale_handle(99, [0.0; 3], rot, &mut scale_val, None, None)
            .active
    );
    let scale_shapes: Vec<ToolShape> = serde_json::from_value(scale_ctx.finish()).unwrap();
    let line_colors: Vec<[f32; 4]> = scale_shapes
        .iter()
        .filter_map(|s| match s {
            ToolShape::Line { color, .. } => Some(*color),
            _ => None,
        })
        .collect();
    assert_eq!(line_colors.len(), 3);
    assert_eq!(line_colors[0], crate::handles::ACTIVE_COLOR);
    assert_ne!(line_colors[1], line_colors[0]);

    let mut scale_y_handles = EditorHandles::new();
    let mut scale_y = [1.0, 3.0, 1.0];
    let y_down = pointer_at(ToolPointerPhase::Down, vp, vs, Vec3::new(0.0, scale_drag_x, 0.0));
    assert!(
        scale_y_handles
            .scale_handle(31, [0.0; 3], rot, &mut scale_y, Some(&y_down), None)
            .active
    );
    let y_drag = pointer_at(
        ToolPointerPhase::Drag,
        vp,
        vs,
        Vec3::new(0.0, scale_drag_x + expected_scale, 0.0),
    );
    scale_y_handles.scale_handle(31, [0.0; 3], rot, &mut scale_y, Some(&y_drag), None);
    assert!((scale_y[1] - 6.0).abs() < 0.25, "got {scale_y:?}");

    let mut slider_pos = [0.0, 0.0, 0.0];
    assert!(
        !handles
            .slider(50, &mut slider_pos, [1.0, 0.0, 0.0], 14.0, None, None)
            .hot
    );
    let slider_hover = pointer_at(ToolPointerPhase::Move, vp, vs, Vec3::ZERO);
    assert!(
        handles
            .slider(50, &mut slider_pos, [1.0, 0.0, 0.0], 14.0, Some(&slider_hover), None)
            .hot
    );
    assert!(
        !handles
            .slider(98, &mut slider_pos, [1.0, 0.0, 0.0], 14.0, None, None)
            .hot
    );

    let mut radius = 2.0;
    for pt in [
        Vec3::new(2.0, 0.0, 0.0),
        Vec3::new(-2.0, 0.0, 0.0),
        Vec3::new(0.0, 2.0, 0.0),
        Vec3::new(0.0, -2.0, 0.0),
    ] {
        let mv = pointer_at(ToolPointerPhase::Move, vp, vs, pt);
        assert!(
            handles
                .radius_handle(40, [0.0; 3], [0.0, 0.0, 1.0], &mut radius, Some(&mv), None)
                .hot,
            "missed {pt:?}"
        );
    }
}

#[test]
fn position_and_scale_handles_track_hover_and_matching_id_state() {
    let (vp, vs) = test_view();
    let mut handles = EditorHandles::new();
    let mut pos = [0.0, 0.0, 0.0];
    let rot = [0.0, 0.0, 0.0, 1.0];
    let mut scale_val = [1.0, 1.0, 1.0];

    let initial_pos = handles.position_handle(11, &mut pos, rot, None, None);
    assert!(!initial_pos.hot);
    let hover_x = pointer_at(ToolPointerPhase::Move, vp, vs, Vec3::new(0.2, 0.0, 0.0));
    let hovered_pos = handles.position_handle(11, &mut pos, rot, Some(&hover_x), None);
    assert!(hovered_pos.hot);
    assert!(!hovered_pos.active);
    let miss_pos = pointer_at(ToolPointerPhase::Move, vp, vs, Vec3::new(0.0, 4.0, 4.0));
    assert!(!handles.position_handle(11, &mut pos, rot, Some(&miss_pos), None).hot);

    let initial_scale = handles.scale_handle(32, [0.0; 3], rot, &mut scale_val, None, None);
    assert!(!initial_scale.hot);
    assert!(!initial_scale.active);
    let hovered_scale = handles.scale_handle(32, [0.0; 3], rot, &mut scale_val, Some(&hover_x), None);
    assert!(hovered_scale.hot);
    assert!(!hovered_scale.active);
    assert!(!handles.scale_handle(99, [0.0; 3], rot, &mut scale_val, None, None).hot);
    let miss_scale = pointer_at(ToolPointerPhase::Move, vp, vs, Vec3::new(0.0, 4.0, 4.0));
    assert!(
        !handles
            .scale_handle(32, [0.0; 3], rot, &mut scale_val, Some(&miss_scale), None)
            .hot
    );
}

#[test]
fn rotation_handle_hit_rings_requires_strictly_less_than_threshold() {
    let (vp, vs) = test_view();
    let mut handles = EditorHandles::new();
    let mut rot_val = [0.0, 0.0, 0.0, 1.0];

    let mut at_threshold = pointer_at(ToolPointerPhase::Move, vp, vs, Vec3::ZERO);
    at_threshold.position = [410.0, 330.0];
    assert!(
        !handles
            .rotation_handle(61, [0.0; 3], &mut rot_val, Some(&at_threshold), None)
            .hot
    );

    let mut inside_threshold = at_threshold;
    inside_threshold.position = [409.5, 330.0];
    assert!(
        handles
            .rotation_handle(61, [0.0; 3], &mut rot_val, Some(&inside_threshold), None)
            .hot
    );
}
