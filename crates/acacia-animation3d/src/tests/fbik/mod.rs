use super::*;
use crate::graph::node::{
    AnimationFullBodyIKBoneSetting, AnimationFullBodyIKEffector, AnimationFullBodyIKSolverSettings, FullBodyIKConfig,
};
use acacia_animation_core::{AnimationParameters, ParameterLayout};
use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

/// Build a simple 3-bone chain: Root -> Spine -> Hand.
/// Root at origin, Spine at (0,1,0), Hand at (0,2,0).
fn make_chain_skeleton() -> Skeleton3D {
    let rest = vec![
        BoneTransform {
            translation: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
        BoneTransform {
            translation: Vec3::new(0.0, 1.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
        BoneTransform {
            translation: Vec3::new(0.0, 1.0, 0.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    ];
    Skeleton3D::new(
        vec!["Root".into(), "Spine".into(), "Hand".into()],
        vec![-1, 0, 1],
        rest,
        vec![Mat4::IDENTITY; 3],
    )
}

fn make_default_solver() -> AnimationFullBodyIKSolverSettings {
    AnimationFullBodyIKSolverSettings {
        iterations: 20,
        mass_multiplier: 1.0,
        allow_stretch: false,
        max_angle: 180.0, // degrees — converted to radians by solver
        over_relaxation: 1.0,
        root_behavior: FullBodyIKRootBehavior::Free,
    }
}

fn make_params_with_target(target: Vec3) -> (ParameterLayout, AnimationParameters) {
    let mut vec3_names = std::collections::HashMap::new();
    vec3_names.insert("target_pos".to_string(), 0u16);
    vec3_names.insert("target_rot".to_string(), 1u16);
    let mut layout = ParameterLayout::default();
    *acacia_animation_core::engine::parameter_layout_vec3_names_mut(&mut layout) = vec3_names;
    let mut params = AnimationParameters::new(&layout);
    acacia_animation_core::engine::animation_parameters_vec3s_mut(&mut params)[0] = target;
    acacia_animation_core::engine::animation_parameters_vec3s_mut(&mut params)[1] = Vec3::ZERO;
    (layout, params)
}

#[test]
fn test_fbik_no_effectors() {
    let skeleton = make_chain_skeleton();
    let mut pose = PoseBuffer::from_rest_pose(&skeleton);
    let original_transforms = pose.transforms.clone();

    let config = FullBodyIKConfig {
        effectors: vec![],
        bone_settings: vec![],
        solver: make_default_solver(),
    };

    let layout = ParameterLayout::default();
    let params = AnimationParameters::new(&layout);

    solve_full_body_ik(&skeleton, &mut pose, &config, &params);

    // Pose should be completely unchanged.
    for (i, (a, b)) in pose.transforms.iter().zip(original_transforms.iter()).enumerate() {
        assert!(
            (a.translation - b.translation).length() < 1e-5,
            "bone {i} translation changed"
        );
        assert!(a.rotation.dot(b.rotation).abs() > 0.9999, "bone {i} rotation changed");
    }
}

#[test]
fn test_fbik_single_effector() {
    let skeleton = make_chain_skeleton();
    let mut pose = PoseBuffer::from_rest_pose(&skeleton);

    // Target: pull the hand (bone 2) to (1, 2, 0) — slightly to the right.
    let target = Vec3::new(1.0, 2.0, 0.0);
    let (_layout, params) = make_params_with_target(target);

    let config = FullBodyIKConfig {
        effectors: vec![AnimationFullBodyIKEffector {
            bone_index: 2,
            target_position_param: 0,
            target_rotation_param: 1,
            position_alpha: 1.0,
            rotation_alpha: 0.0,
            strength: 1.0,
            chain_depth: 2,
        }],
        bone_settings: vec![],
        solver: make_default_solver(),
    };

    solve_full_body_ik(&skeleton, &mut pose, &config, &params);

    // Verify the hand has moved toward the target.
    let model = compute_model_space(&skeleton, &pose);
    let hand_pos = model[2].w_axis.truncate();
    let initial_hand_pos = Vec3::new(0.0, 2.0, 0.0);

    // The hand should be closer to the target than its initial position.
    let dist_to_target = (hand_pos - target).length();
    let initial_dist = (initial_hand_pos - target).length();

    assert!(
        dist_to_target < initial_dist,
        "hand should move toward target: dist_to_target={dist_to_target}, \
             initial_dist={initial_dist}, hand_pos={hand_pos}"
    );
}

#[test]
fn test_fbik_pinned_root() {
    let skeleton = make_chain_skeleton();
    let mut pose = PoseBuffer::from_rest_pose(&skeleton);

    // Pull hand far away, with root pinned.
    let target = Vec3::new(5.0, 0.0, 0.0);
    let (_layout, params) = make_params_with_target(target);

    let mut solver = make_default_solver();
    solver.root_behavior = FullBodyIKRootBehavior::Pinned;

    let config = FullBodyIKConfig {
        effectors: vec![AnimationFullBodyIKEffector {
            bone_index: 2,
            target_position_param: 0,
            target_rotation_param: 1,
            position_alpha: 1.0,
            rotation_alpha: 0.0,
            strength: 1.0,
            chain_depth: 2,
        }],
        bone_settings: vec![],
        solver,
    };

    solve_full_body_ik(&skeleton, &mut pose, &config, &params);

    // Root bone should remain at the origin (translation unchanged).
    let root_trans = pose.transforms[0].translation;
    assert!(
        root_trans.length() < 1e-4,
        "pinned root should stay at origin, got {root_trans}"
    );
}

#[test]
fn test_clamp_rotation() {
    // Identity should remain identity.
    let identity = clamp_rotation(Quat::IDENTITY, 1.0);
    assert!(identity.dot(Quat::IDENTITY).abs() > 0.9999);

    // A 90-degree rotation clamped to 45 degrees.
    let rot90 = Quat::from_rotation_y(FRAC_PI_2);
    let clamped = clamp_rotation(rot90, FRAC_PI_4);

    // Extract the angle of the clamped rotation.
    let (axis, angle) = clamped.to_axis_angle();
    assert!(angle <= FRAC_PI_4 + 1e-4, "clamped angle {angle} should be <= PI/4");
    // The axis should still be Y.
    assert!(axis.y.abs() > 0.99, "rotation axis should be Y, got {axis}");

    // Zero max_angle should return identity.
    let zero_clamped = clamp_rotation(rot90, 0.0);
    assert!(zero_clamped.dot(Quat::IDENTITY).abs() > 0.9999);
}

#[test]
fn test_apply_axis_limits() {
    // A rotation with components on all axes, lock X and Z.
    let rot = Quat::from_euler(glam::EulerRot::XYZ, 0.5, 0.3, 0.4);
    let limited = apply_axis_limits(
        rot,
        &AnimationAxisLimit::Locked,
        &AnimationAxisLimit::Free,
        &AnimationAxisLimit::Locked,
    );

    // Decompose result: X and Z should be zero.
    let (x, y, z) = limited.to_euler(glam::EulerRot::XYZ);
    assert!(x.abs() < 1e-4, "X should be locked to 0, got {x}");
    assert!(z.abs() < 1e-4, "Z should be locked to 0, got {z}");
    assert!((y - 0.3).abs() < 1e-4, "Y should be preserved, got {y}");
}

#[test]
fn test_compute_model_space_chain() {
    let skeleton = make_chain_skeleton();
    let pose = PoseBuffer::from_rest_pose(&skeleton);
    let model = compute_model_space(&skeleton, &pose);

    // Root at origin.
    let root_pos = model[0].w_axis.truncate();
    assert!(root_pos.length() < 1e-5);

    // Spine at (0,1,0).
    let spine_pos = model[1].w_axis.truncate();
    assert!((spine_pos - Vec3::new(0.0, 1.0, 0.0)).length() < 1e-5);

    // Hand at (0,2,0).
    let hand_pos = model[2].w_axis.truncate();
    assert!((hand_pos - Vec3::new(0.0, 2.0, 0.0)).length() < 1e-5);
}

#[test]
fn pre_pull_moves_the_skeleton_by_the_strength_weighted_mean_displacement() {
    let skeleton = make_chain_skeleton();
    let mut pose = PoseBuffer::from_rest_pose(&skeleton);
    let mut layout = ParameterLayout::default();
    *acacia_animation_core::engine::parameter_layout_vec3_names_mut(&mut layout) =
        [("spine", 0u16), ("hand", 1), ("rotation", 2)]
            .into_iter()
            .map(|(name, index)| (name.to_string(), index))
            .collect();
    let mut params = AnimationParameters::new(&layout);
    acacia_animation_core::engine::animation_parameters_vec3s_mut(&mut params)[0] = Vec3::new(1.0, 1.0, 0.0);
    acacia_animation_core::engine::animation_parameters_vec3s_mut(&mut params)[1] = Vec3::new(0.0, 2.0, 2.0);
    // No effector pulls a chain or its own bone, so only the pre-pull moves.
    let effector = |bone_index, target_position_param, strength| AnimationFullBodyIKEffector {
        bone_index,
        target_position_param,
        target_rotation_param: 2,
        position_alpha: 0.0,
        rotation_alpha: 0.0,
        strength,
        chain_depth: 0,
    };
    let config = FullBodyIKConfig {
        effectors: vec![effector(1, 0, 1.0), effector(2, 1, 3.0)],
        bone_settings: vec![],
        solver: AnimationFullBodyIKSolverSettings {
            allow_stretch: true,
            root_behavior: FullBodyIKRootBehavior::PrePull,
            ..make_default_solver()
        },
    };

    solve_full_body_ik(&skeleton, &mut pose, &config, &params);

    // The spine is (1, 0, 0) from its target at weight 1, the hand (0, 0, 2)
    // from its own at weight 3.
    let shift = Vec3::new(0.25, 0.0, 1.5);
    let model = compute_model_space(&skeleton, &pose);
    for (bone, rest) in [Vec3::ZERO, Vec3::Y, 2.0 * Vec3::Y].into_iter().enumerate() {
        let position = model[bone].w_axis.truncate();
        assert!((position - (rest + shift)).length() < 1e-5, "bone {bone} at {position}");
    }
}

#[test]
fn a_bone_with_no_rotation_stiffness_is_not_pulled_toward_its_rest_rotation() {
    let solve = |rest_rotation: Quat| {
        let mut skeleton = make_chain_skeleton();
        skeleton.rest_pose[1].rotation = rest_rotation;
        let mut pose = PoseBuffer::from_rest_pose(&skeleton);
        pose.transforms[1].rotation = Quat::from_xyzw(0.4, 0.5, 0.3, 0.7).normalize();
        let (_layout, params) = make_params_with_target(Vec3::ZERO);
        // The effector neither pulls its chain nor moves its bone, so only the
        // spine's constraint pass touches the pose.
        let config = FullBodyIKConfig {
            effectors: vec![AnimationFullBodyIKEffector {
                bone_index: 2,
                target_position_param: 0,
                target_rotation_param: 1,
                position_alpha: 0.0,
                rotation_alpha: 0.0,
                strength: 1.0,
                chain_depth: 0,
            }],
            bone_settings: vec![AnimationFullBodyIKBoneSetting {
                bone_index: 1,
                rotation_stiffness: 0.0,
                position_stiffness: 0.0,
                preferred_angles: Vec3::ZERO,
                use_preferred_angles: false,
                x_limit: AnimationAxisLimit::Free,
                y_limit: AnimationAxisLimit::Free,
                z_limit: AnimationAxisLimit::Free,
            }],
            solver: make_default_solver(),
        };
        solve_full_body_ik(&skeleton, &mut pose, &config, &params);
        pose.transforms
    };

    // Each rest is the identity or a half turn, so the solver's step into and
    // out of rest-relative space only permutes and negates the rotation: with
    // nothing pulling toward the rest, every solve is the same bit for bit.
    let unrotated = solve(Quat::IDENTITY);
    for rest_rotation in [
        Quat::from_xyzw(1.0, 0.0, 0.0, 0.0),
        Quat::from_xyzw(0.0, 1.0, 0.0, 0.0),
        Quat::from_xyzw(0.0, 0.0, 1.0, 0.0),
    ] {
        assert_eq!(solve(rest_rotation), unrotated, "rest rotation {rest_rotation}");
    }
}
