//! Full Body IK (PBIK-style) — a multi-effector whole-skeleton IK solver.
//!
//! Implements iterative constraint projection to satisfy multiple effector
//! targets simultaneously while respecting per-bone stiffness and joint limits.

use glam::{Mat4, Quat, Vec3};

use crate::graph::node::{AxisLimit, FBIKRootBehavior, FullBodyIKConfig};
use crate::graph::parameter::AnimationParameters;
use crate::pose::PoseBuffer;
use crate::skeleton::{BoneTransform, Skeleton};

// ---------------------------------------------------------------------------
// Public solver entry point
// ---------------------------------------------------------------------------

/// Full Body IK solver (Position-Based IK).
///
/// Modifies the pose in-place to satisfy multiple effector targets simultaneously.
/// Uses iterative constraint projection following the algorithm in spec section 9.5.
pub fn solve_full_body_ik(
    skeleton: &Skeleton,
    pose: &mut PoseBuffer,
    config: &FullBodyIKConfig,
    params: &AnimationParameters,
) {
    if config.effectors.is_empty() {
        return;
    }

    let bone_count = skeleton.bone_count as usize;
    if bone_count == 0 || pose.transforms.len() != bone_count {
        return;
    }

    // Step 1: Compute model-space transforms from the current local-space pose.
    let mut model_space = compute_model_space(skeleton, pose);

    // Step 2: Pre-pull root if configured.
    if config.solver.root_behavior == FBIKRootBehavior::PrePull {
        pre_pull_root(skeleton, &mut model_space, config, params);
    }

    // Step 3: Pull chains — pre-rotate each chain rigidly toward its target.
    // mass_multiplier scales effector pull strength (higher = stronger pull).
    pull_chains(
        skeleton,
        &mut model_space,
        config,
        params,
        config.solver.mass_multiplier,
    );

    // Step 4: Iterative constraint projection.
    let iterations = config.solver.iterations.max(1) as usize;
    let max_angle = config.solver.max_angle.to_radians();
    let over_relaxation = config.solver.over_relaxation.clamp(0.0, 2.0);

    // Build a lookup for bone settings by bone index.
    let bone_settings = &config.bone_settings;

    for _iter in 0..iterations {
        // For each effector: pull the effector bone toward its target.
        for effector in &config.effectors {
            let bi = effector.bone_index as usize;
            if bi >= bone_count {
                continue;
            }

            let target_pos = params.vec3(effector.target_position_param);
            let current_pos = model_space[bi].w_axis.truncate();

            // Weighted pull toward target position, scaled by over_relaxation
            // for convergence control (>1 overshoots for faster convergence).
            let alpha = effector.strength * effector.position_alpha;
            if alpha > 0.0 {
                let new_pos = current_pos.lerp(target_pos, alpha.clamp(0.0, 1.0));
                let delta = (new_pos - current_pos) * over_relaxation;

                // Move the effector bone.
                model_space[bi] = Mat4::from_translation(delta) * model_space[bi];

                // Propagate up the chain: adjust ancestors to accommodate.
                propagate_up_chain(
                    skeleton,
                    &mut model_space,
                    effector.bone_index,
                    effector.chain_depth,
                    max_angle,
                    config.solver.root_behavior == FBIKRootBehavior::Pinned,
                );
            }
        }

        // Apply per-bone constraints: stiffness and joint limits.
        for setting in bone_settings {
            let bi = setting.bone_index as usize;
            if bi >= bone_count {
                continue;
            }

            let parent_idx = skeleton.parent_indices[bi];
            let parent_model = if parent_idx >= 0 {
                model_space[parent_idx as usize]
            } else {
                Mat4::IDENTITY
            };

            // Extract current local transform.
            let local = to_local_space(&model_space[bi], &parent_model);

            // Apply rotation stiffness: blend toward rest pose rotation.
            let rest_rot = skeleton.rest_pose[bi].rotation;
            let stiffness = setting.rotation_stiffness.clamp(0.0, 1.0);
            let blended_rot = if stiffness > 0.0 {
                local.rotation.slerp(rest_rot, stiffness)
            } else {
                local.rotation
            };

            // Apply position stiffness: blend toward rest pose translation.
            let rest_trans = skeleton.rest_pose[bi].translation;
            let pos_stiffness = setting.position_stiffness.clamp(0.0, 1.0);
            let blended_trans = if pos_stiffness > 0.0 {
                local.translation.lerp(rest_trans, pos_stiffness)
            } else {
                local.translation
            };

            // Apply axis limits.
            let limited_rot = apply_axis_limits(
                blended_rot,
                &setting.x_limit,
                &setting.y_limit,
                &setting.z_limit,
            );

            // Clamp per-bone rotation to max_angle per iteration.
            let rest_relative = rest_rot.conjugate() * limited_rot;
            let clamped_relative = clamp_rotation(rest_relative, max_angle);
            let final_rot = rest_rot * clamped_relative;

            // Reconstruct local transform.
            let new_local = BoneTransform {
                translation: blended_trans,
                rotation: final_rot,
                scale: local.scale,
            };

            // Recompute model-space for this bone and all descendants.
            model_space[bi] = parent_model * new_local.to_mat4();

            // Update descendants in topological order.
            for child in (bi + 1)..bone_count {
                let cp = skeleton.parent_indices[child];
                if cp >= 0 {
                    let child_local_bt =
                        to_local_space(&model_space[child], &model_space[cp as usize]);
                    model_space[child] = model_space[cp as usize] * child_local_bt.to_mat4();
                }
            }
        }
    }

    // Step 5: Apply rotation effectors — blend effector bone rotations toward
    // their target rotations after position solving.
    for effector in &config.effectors {
        let bi = effector.bone_index as usize;
        if bi >= bone_count {
            continue;
        }
        let rot_alpha = effector.strength * effector.rotation_alpha;
        if rot_alpha > 1e-6 {
            let target_rot_vec = params.vec3(effector.target_rotation_param);
            let target_rot = Quat::from_euler(
                glam::EulerRot::XYZ,
                target_rot_vec.x,
                target_rot_vec.y,
                target_rot_vec.z,
            );
            let parent_idx = skeleton.parent_indices[bi];
            let parent_model = if parent_idx >= 0 {
                model_space[parent_idx as usize]
            } else {
                Mat4::IDENTITY
            };
            let local = to_local_space(&model_space[bi], &parent_model);
            let blended_rot = local.rotation.slerp(target_rot, rot_alpha.clamp(0.0, 1.0));
            let new_local = BoneTransform {
                rotation: blended_rot,
                ..local
            };
            model_space[bi] = parent_model * new_local.to_mat4();
        }
    }

    // Step 6: Write back — convert model-space to local-space and write to pose.
    for i in 0..bone_count {
        let parent_idx = skeleton.parent_indices[i];
        let parent_model = if parent_idx >= 0 {
            model_space[parent_idx as usize]
        } else {
            Mat4::IDENTITY
        };
        let mut local = to_local_space(&model_space[i], &parent_model);

        // When stretching is disabled, preserve original bone lengths by
        // restoring the rest-pose translation magnitude.
        if !config.solver.allow_stretch {
            let rest_len = skeleton.rest_pose[i].translation.length();
            let solved_len = local.translation.length();
            if solved_len > 1e-8 {
                local.translation *= rest_len / solved_len;
            }
        }

        pose.transforms[i] = local;
    }
}

// ---------------------------------------------------------------------------
// Internal helpers
// ---------------------------------------------------------------------------

/// Extract rotation from a model-space matrix, correctly handling non-uniform
/// scale by normalizing column vectors before decomposition.
fn rotation_from_model_mat4(m: &Mat4) -> Quat {
    let col0 = m.col(0).truncate().normalize_or_zero();
    let col1 = m.col(1).truncate().normalize_or_zero();
    let col2 = m.col(2).truncate().normalize_or_zero();
    Quat::from_mat3(&glam::Mat3::from_cols(col0, col1, col2))
}

/// Forward kinematic pass: compute model-space Mat4 for all bones.
fn compute_model_space(skeleton: &Skeleton, pose: &PoseBuffer) -> Vec<Mat4> {
    let bone_count = skeleton.bone_count as usize;
    let mut model = vec![Mat4::IDENTITY; bone_count];

    for i in 0..bone_count {
        let local = pose.transforms[i].to_mat4();
        let parent_idx = skeleton.parent_indices[i];
        if parent_idx >= 0 {
            model[i] = model[parent_idx as usize] * local;
        } else {
            model[i] = local;
        }
    }

    model
}

/// Convert model-space transform back to local-space relative to parent.
fn to_local_space(model: &Mat4, parent_model: &Mat4) -> BoneTransform {
    let local_mat = parent_model.inverse() * *model;
    BoneTransform::from_mat4(&local_mat)
}

/// Clamp a rotation quaternion to `max_angle` (in radians) from identity.
fn clamp_rotation(q: Quat, max_angle: f32) -> Quat {
    if max_angle <= 0.0 {
        return Quat::IDENTITY;
    }

    // Ensure we work with the shortest-arc representation.
    let q = if q.w < 0.0 { -q } else { q };

    let half_angle = q.w.clamp(-1.0, 1.0).acos();
    let angle = 2.0 * half_angle;

    if angle <= max_angle {
        return q;
    }

    // Scale the rotation to max_angle.
    let sin_half = half_angle.sin();
    if sin_half.abs() < 1e-8 {
        return Quat::IDENTITY;
    }

    let new_half = max_angle * 0.5;
    let scale = new_half.sin() / sin_half;
    Quat::from_xyzw(q.x * scale, q.y * scale, q.z * scale, new_half.cos()).normalize()
}

/// Apply axis limits to a rotation by decomposing into Euler angles (XYZ order),
/// clamping each axis, and reconstructing.
fn apply_axis_limits(
    rotation: Quat,
    x_limit: &AxisLimit,
    y_limit: &AxisLimit,
    z_limit: &AxisLimit,
) -> Quat {
    let (mut x, mut y, mut z) = euler_from_quat(rotation);

    x = clamp_axis(x, x_limit);
    y = clamp_axis(y, y_limit);
    z = clamp_axis(z, z_limit);

    quat_from_euler(x, y, z)
}

/// Decompose a quaternion into intrinsic XYZ Euler angles (radians).
fn euler_from_quat(q: Quat) -> (f32, f32, f32) {
    // Extract Euler angles using the same convention as glam's to_euler.
    let (x, y, z) = q.to_euler(glam::EulerRot::XYZ);
    (x, y, z)
}

/// Reconstruct a quaternion from intrinsic XYZ Euler angles (radians).
fn quat_from_euler(x: f32, y: f32, z: f32) -> Quat {
    Quat::from_euler(glam::EulerRot::XYZ, x, y, z)
}

/// Clamp an angle (radians) according to an AxisLimit.
/// AxisLimit min/max values are specified in degrees per the spec and are
/// converted to radians here before clamping.
fn clamp_axis(angle: f32, limit: &AxisLimit) -> f32 {
    match limit {
        AxisLimit::Free => angle,
        AxisLimit::Locked => 0.0,
        AxisLimit::Limited { min, max } => angle.clamp(min.to_radians(), max.to_radians()),
    }
}

/// Pre-pull root: compute weighted average displacement from all effectors
/// and translate the root bone by that average.
fn pre_pull_root(
    skeleton: &Skeleton,
    model_space: &mut [Mat4],
    config: &FullBodyIKConfig,
    params: &AnimationParameters,
) {
    let bone_count = skeleton.bone_count as usize;
    let mut weighted_displacement = Vec3::ZERO;
    let mut total_weight = 0.0f32;

    for effector in &config.effectors {
        let bi = effector.bone_index as usize;
        if bi >= bone_count {
            continue;
        }
        let target_pos = params.vec3(effector.target_position_param);
        let current_pos = model_space[bi].w_axis.truncate();
        let displacement = target_pos - current_pos;
        let weight = effector.strength;
        weighted_displacement += displacement * weight;
        total_weight += weight;
    }

    if total_weight > 0.0 {
        let avg_displacement = weighted_displacement / total_weight;

        // Translate all bones by the root displacement (shifts the entire skeleton).
        let translation = Mat4::from_translation(avg_displacement);
        for m in model_space.iter_mut().take(bone_count) {
            *m = translation * *m;
        }
    }
}

/// Pull chains: for each effector, identify the chain from effector bone to
/// nearest fork (or chain_depth ancestors), and pre-rotate each chain rigidly
/// toward its target for faster convergence.
fn pull_chains(
    skeleton: &Skeleton,
    model_space: &mut [Mat4],
    config: &FullBodyIKConfig,
    params: &AnimationParameters,
    mass_multiplier: f32,
) {
    let bone_count = skeleton.bone_count as usize;

    for effector in &config.effectors {
        let bi = effector.bone_index as usize;
        if bi >= bone_count {
            continue;
        }

        let target_pos = params.vec3(effector.target_position_param);
        let effector_pos = model_space[bi].w_axis.truncate();

        // Walk up the chain to find the chain root.
        let mut chain_root = bi;
        let mut depth = 0u16;
        while depth < effector.chain_depth {
            let parent_idx = skeleton.parent_indices[chain_root];
            if parent_idx < 0 {
                break;
            }
            chain_root = parent_idx as usize;
            depth += 1;
        }

        let pivot = model_space[chain_root].w_axis.truncate();
        let from_dir = effector_pos - pivot;
        let to_dir = target_pos - pivot;

        if from_dir.length_squared() < 1e-10 || to_dir.length_squared() < 1e-10 {
            continue;
        }

        let from_norm = from_dir.normalize();
        let to_norm = to_dir.normalize();

        // Compute rotation from current direction to target direction.
        let rotation = Quat::from_rotation_arc(from_norm, to_norm);

        // Apply partial rotation weighted by effector strength and mass_multiplier.
        let pull_strength = (effector.strength * mass_multiplier).clamp(0.0, 1.0);
        let partial_rot = Quat::IDENTITY.slerp(rotation, pull_strength);
        let rotation_mat = Mat4::from_quat(partial_rot);

        // Rotate all bones in the chain (from chain_root to effector, and descendants).
        // We rotate around the pivot point.
        let to_origin = Mat4::from_translation(-pivot);
        let from_origin = Mat4::from_translation(pivot);
        let transform = from_origin * rotation_mat * to_origin;

        // Collect all descendants of chain_root (including chain_root itself).
        // We need the index for `is_descendant_of`, so an iterator is less clear.
        #[allow(clippy::needless_range_loop)]
        for i in chain_root..bone_count {
            if i == chain_root || is_descendant_of(skeleton, i, chain_root) {
                model_space[i] = transform * model_space[i];
            }
        }
    }
}

/// Check if bone `child` is a descendant of bone `ancestor` in the skeleton hierarchy.
fn is_descendant_of(skeleton: &Skeleton, child: usize, ancestor: usize) -> bool {
    let mut current = child;
    loop {
        let parent_idx = skeleton.parent_indices[current];
        if parent_idx < 0 {
            return false;
        }
        let parent = parent_idx as usize;
        if parent == ancestor {
            return true;
        }
        if parent >= current {
            // Safety: prevent infinite loop on malformed data.
            return false;
        }
        current = parent;
    }
}

/// Propagate a displacement up the chain from a moved bone toward ancestors.
/// Each ancestor rotates to point toward the updated child position.
fn propagate_up_chain(
    skeleton: &Skeleton,
    model_space: &mut [Mat4],
    start_bone: u16,
    chain_depth: u16,
    max_angle: f32,
    root_pinned: bool,
) {
    let bone_count = model_space.len();
    let mut child_idx = start_bone as usize;
    let mut depth = 0u16;

    while depth < chain_depth {
        if child_idx >= bone_count {
            break;
        }
        let parent_idx = skeleton.parent_indices[child_idx];
        if parent_idx < 0 {
            break;
        }
        let pi = parent_idx as usize;

        // If root is pinned and this is the root bone, skip.
        if root_pinned && skeleton.parent_indices[pi] < 0 {
            break;
        }

        let parent_pos = model_space[pi].w_axis.truncate();
        let child_pos = model_space[child_idx].w_axis.truncate();

        let dir = child_pos - parent_pos;
        if dir.length_squared() < 1e-10 {
            child_idx = pi;
            depth += 1;
            continue;
        }

        // Compute the original direction from parent to child (before the move).
        // We use the current model-space; the child has already been moved.
        // The parent needs to rotate slightly to accommodate.
        let original_child_dir = {
            // Extract the parent's local X axis (first column) as a reference.
            // Actually, we need the direction from parent to the old child position,
            // but we already moved the child. Instead, use the bone's rest direction.
            let rest_child_pos = if child_idx < skeleton.rest_pose.len() {
                skeleton.rest_pose[child_idx].translation
            } else {
                Vec3::Y
            };
            // Transform rest direction by parent's model rotation.
            let parent_rot = rotation_from_model_mat4(&model_space[pi]);
            parent_rot * rest_child_pos.normalize_or_zero()
        };

        let new_dir = dir.normalize();
        if original_child_dir.length_squared() < 1e-10 {
            child_idx = pi;
            depth += 1;
            continue;
        }

        let correction = Quat::from_rotation_arc(original_child_dir.normalize(), new_dir);

        // Clamp the correction to max_angle.
        let clamped = clamp_rotation(correction, max_angle);

        // Apply the rotation to the parent around its position.
        let pivot = parent_pos;
        let to_origin = Mat4::from_translation(-pivot);
        let from_origin = Mat4::from_translation(pivot);
        let rot_mat = Mat4::from_quat(clamped);
        let transform = from_origin * rot_mat * to_origin;

        model_space[pi] = transform * model_space[pi];

        // Also update all descendants of this parent (except the chain we came from,
        // which is already positioned).
        for d in (pi + 1)..bone_count {
            let dp = skeleton.parent_indices[d];
            if dp >= 0 && is_descendant_of(skeleton, d, pi) && d != child_idx {
                // Recompute from parent.
                let dl = to_local_space(&model_space[d], &model_space[dp as usize]);
                model_space[d] = model_space[dp as usize] * dl.to_mat4();
            }
        }

        child_idx = pi;
        depth += 1;
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::graph::node::{FBIKEffector, FBIKSolverSettings, FullBodyIKConfig};
    use crate::graph::parameter::{AnimationParameters, ParameterLayout};
    use std::f32::consts::{FRAC_PI_2, FRAC_PI_4};

    /// Build a simple 3-bone chain: Root -> Spine -> Hand.
    /// Root at origin, Spine at (0,1,0), Hand at (0,2,0).
    fn make_chain_skeleton() -> Skeleton {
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
        Skeleton::new(
            vec!["Root".into(), "Spine".into(), "Hand".into()],
            vec![-1, 0, 1],
            rest,
            vec![Mat4::IDENTITY; 3],
        )
    }

    fn make_default_solver() -> FBIKSolverSettings {
        FBIKSolverSettings {
            iterations: 20,
            mass_multiplier: 1.0,
            allow_stretch: false,
            max_angle: 180.0, // degrees — converted to radians by solver
            over_relaxation: 1.0,
            root_behavior: FBIKRootBehavior::Free,
        }
    }

    fn make_params_with_target(target: Vec3) -> (ParameterLayout, AnimationParameters) {
        let mut vec3_names = std::collections::HashMap::new();
        vec3_names.insert("target_pos".to_string(), 0u16);
        vec3_names.insert("target_rot".to_string(), 1u16);
        let layout = ParameterLayout {
            float_names: Default::default(),
            bool_names: Default::default(),
            int_names: Default::default(),
            trigger_names: Default::default(),
            vec3_names,
        };
        let mut params = AnimationParameters::new(&layout);
        params.vec3s[0] = target;
        params.vec3s[1] = Vec3::ZERO;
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

        let layout = ParameterLayout {
            float_names: Default::default(),
            bool_names: Default::default(),
            int_names: Default::default(),
            trigger_names: Default::default(),
            vec3_names: Default::default(),
        };
        let params = AnimationParameters::new(&layout);

        solve_full_body_ik(&skeleton, &mut pose, &config, &params);

        // Pose should be completely unchanged.
        for (i, (a, b)) in pose
            .transforms
            .iter()
            .zip(original_transforms.iter())
            .enumerate()
        {
            assert!(
                (a.translation - b.translation).length() < 1e-5,
                "bone {i} translation changed"
            );
            assert!(
                a.rotation.dot(b.rotation).abs() > 0.9999,
                "bone {i} rotation changed"
            );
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
            effectors: vec![FBIKEffector {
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
        solver.root_behavior = FBIKRootBehavior::Pinned;

        let config = FullBodyIKConfig {
            effectors: vec![FBIKEffector {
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
        assert!(
            angle <= FRAC_PI_4 + 1e-4,
            "clamped angle {angle} should be <= PI/4"
        );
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
            &AxisLimit::Locked,
            &AxisLimit::Free,
            &AxisLimit::Locked,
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
}
