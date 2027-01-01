use super::*;

fn parameters_with_target(target: Vec3) -> AnimationParameters {
    let mut layout = ParameterLayout::default();
    acacia_animation_core::engine::parameter_layout_vec3_names_mut(&mut layout).insert("target".to_string(), 0);
    acacia_animation_core::engine::parameter_layout_vec3_defaults_mut(&mut layout).push(target);
    AnimationParameters::new(&layout)
}

fn look_at_nodes(config: LookAtConfig) -> Vec<GraphNode> {
    vec![
        GraphNode::RestPose { out: 0 },
        GraphNode::LookAt {
            input: 0,
            config,
            state_offset: 0,
            out: 1,
        },
        GraphNode::Output { input: 1 },
    ]
}

/// A look-at limited to `horizontal` and `vertical` degrees.
fn config(weight: f32, speed: f32, horizontal: f32, vertical: f32) -> LookAtConfig {
    LookAtConfig {
        bone_chain: vec![0],
        chain_weights: vec![weight],
        target_param: 0,
        clamp_horizontal: horizontal.to_radians(),
        clamp_vertical: vertical.to_radians(),
        speed,
    }
}

fn yaw_and_elevation(rotation: Quat) -> (f32, f32) {
    let forward = (rotation * Vec3::Z).normalize();
    (forward.x.atan2(forward.z), forward.y.asin())
}

fn evaluate_yaw(
    nodes: &[GraphNode],
    state: &mut [u8],
    arena: &mut PoseArena,
    params: &AnimationParameters,
    ctx: &EvalContext<'_>,
) -> f32 {
    assert_eq!(evaluate(nodes, state, params, arena, ctx), Some(1));
    yaw_and_elevation(arena.slot(1).transforms[0].rotation).0
}

#[test]
fn look_at_converges_across_frames_when_input_is_rest_pose() {
    let skeleton = make_skeleton(1);
    let mut ctx = make_ctx(&skeleton);
    ctx.delta_time = 0.25;
    let params = parameters_with_target(Vec3::new(1.0, 0.0, 1.0));
    let nodes = look_at_nodes(config(1.0, 1.0, 90.0, 90.0));
    let mut state = vec![0; 16];
    let mut arena = PoseArena::new(2, 1);

    let first_yaw = evaluate_yaw(&nodes, &mut state, &mut arena, &params, &ctx);
    let second_yaw = evaluate_yaw(&nodes, &mut state, &mut arena, &params, &ctx);
    let target_yaw = 45.0_f32.to_radians();

    assert!(second_yaw > first_yaw);
    assert!((target_yaw - second_yaw).abs() < (target_yaw - first_yaw).abs());
}

#[test]
fn look_at_response_is_frame_rate_independent() {
    fn yaw_after(delta_time: f32, steps: usize) -> f32 {
        let skeleton = make_skeleton(1);
        let mut ctx = make_ctx(&skeleton);
        ctx.delta_time = delta_time;
        let params = parameters_with_target(Vec3::new(1.0, 0.0, 1.0));
        let nodes = look_at_nodes(config(1.0, 1.0, 90.0, 90.0));
        let mut state = vec![0; 16];
        let mut arena = PoseArena::new(2, 1);
        let mut yaw = 0.0;
        for _ in 0..steps {
            yaw = evaluate_yaw(&nodes, &mut state, &mut arena, &params, &ctx);
        }
        yaw
    }

    let one_step = yaw_after(0.5, 1);
    let two_steps = yaw_after(0.25, 2);

    assert!((one_step - two_steps).abs() < 1e-5);
}

#[test]
fn look_at_response_settles_to_stable_state() {
    let skeleton = make_skeleton(1);
    let mut ctx = make_ctx(&skeleton);
    ctx.delta_time = 1.0 / 60.0;
    let params = parameters_with_target(Vec3::new(1.0, 0.0, 1.0));
    let nodes = look_at_nodes(config(1.0, 10.0, 90.0, 90.0));
    let mut state = vec![0; 16];
    let mut arena = PoseArena::new(2, 1);

    for _ in 0..60 {
        evaluate_yaw(&nodes, &mut state, &mut arena, &params, &ctx);
    }
    let settled_state = state.clone();
    let settled_yaw = evaluate_yaw(&nodes, &mut state, &mut arena, &params, &ctx);

    assert_eq!(state, settled_state);
    assert!((settled_yaw.to_degrees() - 45.0).abs() < 0.01);
}

#[test]
fn settled_look_at_resumes_when_target_changes() {
    let skeleton = make_skeleton(1);
    let mut ctx = make_ctx(&skeleton);
    ctx.delta_time = 1.0 / 60.0;
    let mut params = parameters_with_target(Vec3::new(1.0, 0.0, 1.0));
    let nodes = look_at_nodes(config(1.0, 10.0, 90.0, 90.0));
    let mut state = vec![0; 16];
    let mut arena = PoseArena::new(2, 1);

    for _ in 0..60 {
        evaluate_yaw(&nodes, &mut state, &mut arena, &params, &ctx);
    }
    let settled_state = state.clone();
    acacia_animation_core::engine::animation_parameters_vec3s_mut(&mut params)[0] = Vec3::new(-1.0, 0.0, 1.0);
    let yaw = evaluate_yaw(&nodes, &mut state, &mut arena, &params, &ctx);

    assert_ne!(state, settled_state);
    assert!(yaw < 45.0_f32.to_radians());
}

#[test]
fn look_at_clamps_yaw_and_pitch_independently() {
    let skeleton = make_skeleton(1);
    let mut ctx = make_ctx(&skeleton);
    ctx.delta_time = 1.0;
    let target_yaw = 60.0_f32.to_radians();
    let target_elevation = 50.0_f32.to_radians();
    let target = Vec3::new(
        target_yaw.sin() * target_elevation.cos(),
        target_elevation.sin(),
        target_yaw.cos() * target_elevation.cos(),
    );
    let params = parameters_with_target(target);
    let nodes = look_at_nodes(config(1.0, 1000.0, 30.0, 10.0));
    let mut state = vec![0; 16];
    let mut arena = PoseArena::new(2, 1);

    assert_eq!(evaluate(&nodes, &mut state, &params, &mut arena, &ctx), Some(1));
    let (yaw, elevation) = yaw_and_elevation(arena.slot(1).transforms[0].rotation);

    assert!((yaw.to_degrees() - 30.0).abs() < 1e-3);
    assert!((elevation.to_degrees() - 10.0).abs() < 1e-3);
}

#[test]
fn look_at_chain_weight_controls_final_rotation() {
    let skeleton = make_skeleton(1);
    let mut ctx = make_ctx(&skeleton);
    ctx.delta_time = 1.0;
    let target_yaw = 60.0_f32.to_radians();
    let params = parameters_with_target(Vec3::new(target_yaw.sin(), 0.0, target_yaw.cos()));
    let nodes = look_at_nodes(config(0.5, 1000.0, 90.0, 90.0));
    let mut state = vec![0; 16];
    let mut arena = PoseArena::new(2, 1);

    let first_yaw = evaluate_yaw(&nodes, &mut state, &mut arena, &params, &ctx);
    let second_yaw = evaluate_yaw(&nodes, &mut state, &mut arena, &params, &ctx);

    assert!((first_yaw.to_degrees() - 30.0).abs() < 1e-3);
    assert!((second_yaw.to_degrees() - 30.0).abs() < 1e-3);
}

#[test]
fn look_at_does_not_snap_with_zero_delta_time() {
    let skeleton = make_skeleton(1);
    let mut ctx = make_ctx(&skeleton);
    ctx.delta_time = 0.0;
    let angle = 1.5e-4_f32;
    let params = parameters_with_target(Vec3::new(angle.sin(), 0.0, angle.cos()));
    let nodes = look_at_nodes(config(1.0, 10.0, 90.0, 90.0));
    let mut state = vec![0; 16];
    let mut arena = PoseArena::new(2, 1);

    let yaw = evaluate_yaw(&nodes, &mut state, &mut arena, &params, &ctx);

    assert_eq!(yaw, 0.0);
    assert_eq!(arena.slot(1).transforms[0].rotation, Quat::IDENTITY);
}
