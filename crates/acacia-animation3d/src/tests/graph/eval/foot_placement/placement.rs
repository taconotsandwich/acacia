use super::ground::StepGround;
use super::*;
use crate::skinning::compute_model_space_bone;
use crate::{Animator3D, AnimatorState};
use acacia_loader::Handle;

/// Where the entity's root stands: its feet hang over x = 4.8 and x = 5.2, and
/// ground at the root's height is the flat ground the animation assumes.
const STANDING: Vec3 = Vec3::new(5.0, 1.0, 0.0);

/// Ground at world height `left` under the left foot and `right` under the
/// right one; `None` is a hole.
fn world(left: Option<f32>, right: Option<f32>) -> PhysicsWorld3D {
    PhysicsWorld3D::from_backend(Box::new(StepGround {
        split_x: STANDING.x,
        left,
        right,
    }))
}

fn flat_world() -> PhysicsWorld3D {
    world(Some(STANDING.y), Some(STANDING.y))
}

fn context<'a>(
    skeleton: &'a Skeleton,
    world: &'a PhysicsWorld3D,
    delta_time: f32,
) -> EvalContext<'a> {
    EvalContext {
        delta_time,
        physics_world: Some(world),
        entity_global: Some(Mat4::from_translation(STANDING)),
        ..make_ctx(skeleton)
    }
}

/// `context` for the character scaled uniformly by `scale` about its root.
fn scaled_context<'a>(
    skeleton: &'a Skeleton,
    world: &'a PhysicsWorld3D,
    scale: f32,
) -> EvalContext<'a> {
    EvalContext {
        entity_global: Some(Mat4::from_scale_rotation_translation(
            Vec3::splat(scale),
            Quat::IDENTITY,
            STANDING,
        )),
        ..context(skeleton, world, 1.0 / 60.0)
    }
}

/// Plays `input` for `frames` frames, none of which may report, and returns the
/// last pose.
fn run(
    frames: usize,
    input: &[BoneTransform],
    state: &mut [u8],
    ctx: &EvalContext<'_>,
) -> Vec<BoneTransform> {
    let mut pose = None;
    for _ in 0..frames {
        let (output, result) = place(&config(), input, state, ctx);
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        pose = Some(output);
    }
    pose.expect("at least one frame")
}

/// The rest pose with each leg raised whole by its lift, which to the node is a
/// swing: the foot that far above the flat ground the animation assumes.
fn lifted(skeleton: &Skeleton, left: f32, right: f32) -> Vec<BoneTransform> {
    let mut pose = skeleton.rest_pose.clone();
    pose[2].translation.y += left;
    pose[5].translation.y += right;
    pose
}

fn hip_offset(state: &[u8]) -> f32 {
    read_f32(state, OFFSET)
}

fn model_position(skeleton: &Skeleton, pose: &[BoneTransform], bone: u16) -> Vec3 {
    compute_model_space_bone(skeleton, pose, bone)
        .w_axis
        .truncate()
}

fn near(a: Vec3, b: Vec3) -> bool {
    a.distance(b) < 1e-4
}

#[test]
fn a_step_lowers_the_hips_to_the_lower_foot_and_plants_both_feet() {
    let skeleton = skeleton();
    // A step 0.1 up under the left foot and 0.05 down under the right one.
    let world = world(Some(1.1), Some(0.95));
    let ctx = context(&skeleton, &world, 1.0 / 60.0);
    let mut state = vec![0; STATE_BYTES];

    let pose = run(120, &skeleton.rest_pose, &mut state, &ctx);

    assert!((hip_offset(&state) + 0.05).abs() < 1e-5, "{state:?}");
    assert_eq!(state[..OFFSET as usize], [0; OFFSET as usize]);
    assert!(near(
        model_position(&skeleton, &pose, 1),
        Vec3::new(0.0, 0.95, 0.0)
    ));
    assert!(near(
        model_position(&skeleton, &pose, 4),
        Vec3::new(-0.2, 0.2, 0.0)
    ));
    assert!(near(
        model_position(&skeleton, &pose, 7),
        Vec3::new(0.2, 0.05, 0.0)
    ));
}

#[test]
fn the_hips_approach_the_step_at_the_same_rate_at_any_frame_rate() {
    let skeleton = skeleton();
    let world = world(Some(1.1), Some(0.95));
    let settle = |delta_time: f32, frames: usize| {
        let mut state = vec![0; STATE_BYTES];
        let ctx = context(&skeleton, &world, delta_time);
        let pose = run(frames, &skeleton.rest_pose, &mut state, &ctx);
        (hip_offset(&state), model_position(&skeleton, &pose, 1).y)
    };
    // 0.2 s at speed 5 covers 1 - 1/e of the way to -0.05.
    let expected = -0.05 * (1.0 - (-1.0_f32).exp());

    for (offset, hips) in [settle(0.05, 4), settle(0.025, 8)] {
        assert!((offset - expected).abs() < 1e-5, "{offset} != {expected}");
        assert!((hips - (1.0 + offset)).abs() < 1e-5, "{hips}");
    }
}

#[test]
fn a_turned_leg_keeps_its_animated_bend_direction_when_placed_on_a_step() {
    let skeleton = skeleton();
    let world = world(Some(1.1), Some(0.95));
    let ctx = context(&skeleton, &world, 1.0 / 60.0);
    for angle in [
        0.0,
        std::f32::consts::FRAC_PI_2,
        -std::f32::consts::FRAC_PI_2,
        std::f32::consts::PI,
    ] {
        let mut input = skeleton.rest_pose.clone();
        input[2].rotation = Quat::from_rotation_y(angle);
        input[5].rotation = Quat::from_rotation_y(-angle);
        let pose = run(120, &input, &mut [0; STATE_BYTES], &ctx);
        for [root, mid, foot] in [[2, 3, 4], [5, 6, 7]] {
            let bend = |bones: &[BoneTransform]| {
                let direction =
                    model_position(&skeleton, bones, mid) - model_position(&skeleton, bones, root);
                Vec3::new(direction.x, 0.0, direction.z).normalize()
            };
            assert!(
                bend(&input).dot(bend(&pose)) > 0.999,
                "angle {angle}, knee {mid}"
            );
            let rise = if foot == 4 { 0.1 } else { -0.05 };
            assert!(near(
                model_position(&skeleton, &pose, foot),
                model_position(&skeleton, &input, foot) + Vec3::Y * rise,
            ));
        }
    }
}

#[test]
fn flat_ground_at_the_animated_height_leaves_the_pose_untouched() {
    let skeleton = skeleton();
    let world = world(Some(2.0), Some(2.0));
    let ctx = EvalContext {
        entity_global: Some(Mat4::from_rotation_translation(
            Quat::from_rotation_y(0.7),
            Vec3::new(3.0, 2.0, -1.0),
        )),
        ..context(&skeleton, &world, 1.0 / 60.0)
    };
    let mut state = vec![0; STATE_BYTES];

    for _ in 0..30 {
        assert_eq!(
            run(1, &skeleton.rest_pose, &mut state, &ctx),
            skeleton.rest_pose
        );
        assert_eq!(state, [0; STATE_BYTES]);
    }
}

#[test]
fn a_swinging_foot_over_flat_ground_keeps_its_lift_and_the_hips_stay() {
    let skeleton = skeleton();
    let world = flat_world();
    let ctx = context(&skeleton, &world, 1.0 / 60.0);

    // A ray cast from above the foot itself would not reach the ground under
    // the 0.45 lift.
    for lift in [0.2, 0.45] {
        let input = lifted(&skeleton, lift, 0.0);
        let mut state = vec![0; STATE_BYTES];
        for _ in 0..30 {
            assert_eq!(run(1, &input, &mut state, &ctx), input, "lift {lift}");
            assert_eq!(state, [0; STATE_BYTES]);
        }
    }
}

#[test]
fn walking_on_flat_ground_never_moves_the_hips() {
    let skeleton = skeleton();
    let world = flat_world();
    let ctx = context(&skeleton, &world, 1.0 / 60.0);
    let mut state = vec![0; STATE_BYTES];
    let lifts = [0.05, 0.15, 0.3, 0.45, 0.3, 0.15];

    // Each frame swings one foot and plants the other, alternating.
    for (frame, lift) in lifts.into_iter().cycle().take(24).enumerate() {
        let input = if frame % 2 == 0 {
            lifted(&skeleton, lift, 0.0)
        } else {
            lifted(&skeleton, 0.0, lift)
        };

        let pose = run(1, &input, &mut state, &ctx);

        assert_eq!(pose[1], input[1], "the hips moved on frame {frame}");
        assert_eq!(pose, input, "frame {frame}");
        assert_eq!(state, [0; STATE_BYTES]);
    }
}

#[test]
fn feet_planted_at_a_height_other_than_the_foot_offset_stay_on_flat_ground() {
    let skeleton = skeleton();
    let world = flat_world();
    let ctx = context(&skeleton, &world, 1.0 / 60.0);

    // The animation plants both feet 0.1 above the root.
    for foot_offset in [0.07, 0.15] {
        let config = FootPlacementConfig {
            foot_offset,
            ..config()
        };
        let mut state = vec![0; STATE_BYTES];
        for _ in 0..30 {
            let (pose, result) = place(&config, &skeleton.rest_pose, &mut state, &ctx);
            assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
            assert_eq!(pose, skeleton.rest_pose, "foot offset {foot_offset}");
            assert_eq!(state, [0; STATE_BYTES]);
        }
    }
}

#[test]
fn a_swinging_foot_over_a_step_rises_with_it_and_keeps_its_lift() {
    let skeleton = skeleton();
    // A step 0.1 up under the swinging left foot and 0.05 down under the
    // planted right one.
    let world = world(Some(1.1), Some(0.95));
    let ctx = context(&skeleton, &world, 1.0 / 60.0);

    for lift in [0.2, 0.45] {
        let mut state = vec![0; STATE_BYTES];

        let pose = run(120, &lifted(&skeleton, lift, 0.0), &mut state, &ctx);

        // The hips follow the lower terrain, under the planted foot.
        assert!((hip_offset(&state) + 0.05).abs() < 1e-5, "{state:?}");
        assert!(near(
            model_position(&skeleton, &pose, 1),
            Vec3::new(0.0, 0.95, 0.0)
        ));
        assert!(
            near(
                model_position(&skeleton, &pose, 4),
                Vec3::new(-0.2, 0.2 + lift, 0.0)
            ),
            "lift {lift}"
        );
        assert!(near(
            model_position(&skeleton, &pose, 7),
            Vec3::new(0.2, 0.05, 0.0)
        ));
    }
}

#[test]
fn terrain_beyond_the_max_correction_leaves_its_foot_and_the_hips() {
    let skeleton = skeleton();
    // A drop of 0.35 under the left foot, past the 0.3 max correction, and a
    // step 0.1 up under the right one.
    let world = world(Some(0.65), Some(1.1));
    let ctx = context(&skeleton, &world, 1.0 / 60.0);
    let mut state = vec![0; STATE_BYTES];

    let pose = run(120, &skeleton.rest_pose, &mut state, &ctx);

    assert_eq!(hip_offset(&state), 0.0);
    assert_eq!(pose[..5], skeleton.rest_pose[..5]);
    assert!(near(
        model_position(&skeleton, &pose, 7),
        Vec3::new(0.2, 0.2, 0.0)
    ));
}

#[test]
fn a_scaled_character_on_flat_ground_keeps_its_pose() {
    let skeleton = skeleton();
    let world = flat_world();
    let inputs = [
        skeleton.rest_pose.clone(),
        lifted(&skeleton, 0.2, 0.0),
        lifted(&skeleton, 0.0, 0.45),
    ];

    for scale in [2.0, 0.5] {
        let ctx = scaled_context(&skeleton, &world, scale);
        for input in &inputs {
            let mut state = vec![0; STATE_BYTES];
            for _ in 0..30 {
                assert_eq!(run(1, input, &mut state, &ctx), *input, "scale {scale}");
                assert_eq!(state, [0; STATE_BYTES]);
            }
        }
    }
}

#[test]
fn a_scaled_character_measures_steps_in_model_units() {
    let skeleton = skeleton();
    // At scale 2, a step 0.2 up under the left foot and 0.2 down under the
    // right one are 0.1 each in model units. The ray down to the lower ground
    // runs 1.4 in the world, further than the config's lengths add up to.
    let world = world(Some(1.2), Some(0.8));
    let ctx = scaled_context(&skeleton, &world, 2.0);
    let mut state = vec![0; STATE_BYTES];

    let pose = run(120, &skeleton.rest_pose, &mut state, &ctx);

    assert!((hip_offset(&state) + 0.1).abs() < 1e-5, "{state:?}");
    assert!(near(
        model_position(&skeleton, &pose, 1),
        Vec3::new(0.0, 0.9, 0.0)
    ));
    assert!(near(
        model_position(&skeleton, &pose, 4),
        Vec3::new(-0.2, 0.2, 0.0)
    ));
    assert!(near(
        model_position(&skeleton, &pose, 7),
        Vec3::new(0.2, 0.0, 0.0)
    ));
}

#[test]
fn a_foot_over_a_hole_keeps_its_animated_position_while_the_hips_return() {
    let skeleton = skeleton();
    let step = world(Some(1.1), Some(0.95));
    let hole = world(Some(1.1), None);
    let animated = model_position(&skeleton, &skeleton.rest_pose, 7);
    let mut state = vec![0; STATE_BYTES];
    let ctx = context(&skeleton, &step, 1.0 / 60.0);
    run(120, &skeleton.rest_pose, &mut state, &ctx);
    let lowered = hip_offset(&state);
    let ctx = context(&skeleton, &hole, 1.0 / 60.0);

    let pose = run(1, &skeleton.rest_pose, &mut state, &ctx);

    let returning = hip_offset(&state);
    assert!(
        lowered < returning && returning < 0.0,
        "{lowered} {returning}"
    );
    assert!(near(model_position(&skeleton, &pose, 7), animated));

    let pose = run(120, &skeleton.rest_pose, &mut state, &ctx);

    assert_eq!(hip_offset(&state), 0.0);
    assert_eq!(pose[..2], skeleton.rest_pose[..2]);
    assert_eq!(pose[5..], skeleton.rest_pose[5..]);
    assert!(near(
        model_position(&skeleton, &pose, 4),
        Vec3::new(-0.2, 0.2, 0.0)
    ));
}

#[test]
fn a_world_without_the_entity_transform_reports_and_leaves_the_pose() {
    let skeleton = skeleton();
    let world = world(Some(1.1), Some(0.95));

    assert_unplaced(&EvalContext {
        entity_global: None,
        ..context(&skeleton, &world, 1.0 / 60.0)
    });
}

#[test]
fn restoring_a_captured_state_replays_the_same_next_frame() {
    let skeleton = skeleton();
    let world = world(Some(1.1), Some(0.95));
    let ctx = context(&skeleton, &world, 1.0 / 60.0);
    let handle = Handle::new(AssetId::new());
    handle.set_loading();
    assert!(handle.set_loaded(compile_descriptor(&descriptor()).expect("compile graph")));
    let graph = handle.get().expect("loaded graph");
    let frame = |animator: &mut Animator3D| {
        let mut arena = PoseArena::new(graph.max_concurrent_poses, skeleton.bone_count);
        let result = evaluate_detailed_with_instance(
            &graph.nodes,
            &mut animator.graph_instance,
            &animator.parameters,
            &mut arena,
            &ctx,
        );
        assert!(result.diagnostics.is_empty(), "{:?}", result.diagnostics);
        arena
            .slot(result.output_slot.expect("output pose"))
            .transforms
            .clone()
    };
    let mut animator = Animator3D::from_graph_handle(handle.clone());
    for _ in 0..5 {
        frame(&mut animator);
    }

    let snapshot = animator
        .capture_state()
        .and_then(|state| state.to_bytes())
        .expect("capture");
    let expected = frame(&mut animator);
    for _ in 0..3 {
        frame(&mut animator);
    }
    let state = AnimatorState::from_bytes(&snapshot).expect("decode");
    animator.restore_state(&state).expect("restore");

    assert_eq!(frame(&mut animator), expected);
    // The frame depends on the restored hip offset, not only on the ground.
    assert_ne!(frame(&mut Animator3D::from_graph_handle(handle)), expected);
}
