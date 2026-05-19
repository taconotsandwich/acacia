use glam::{Mat4, Quat, Vec3};

use crate::pose::PoseBuffer;
use crate::skeleton::{BoneTransform, Skeleton};

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

/// Compute model-space transforms for all bones (parent-before-child forward pass).
fn compute_model_transforms(skeleton: &Skeleton, pose: &PoseBuffer) -> Vec<Mat4> {
    let count = skeleton.bone_count as usize;
    let mut model = Vec::with_capacity(count);

    for i in 0..count {
        let local = pose.transforms[i].to_mat4();
        let parent = skeleton.parent_indices[i];
        if parent < 0 {
            model.push(local);
        } else {
            model.push(model[parent as usize] * local);
        }
    }

    model
}

/// Convert a model-space matrix back to a local-space `BoneTransform` relative
/// to the parent's model-space matrix.
fn model_to_local(model_mat: &Mat4, parent_model: &Mat4) -> BoneTransform {
    let local = parent_model.inverse() * *model_mat;
    BoneTransform::from_mat4(&local)
}

/// Extract the translation column from a 4x4 matrix.
fn position_from_mat4(m: &Mat4) -> Vec3 {
    m.col(3).truncate()
}

/// Extract rotation from a model-space matrix, correctly handling non-uniform
/// scale by normalizing column vectors before decomposition.
fn rotation_from_model_mat4(m: &Mat4) -> Quat {
    let col0 = m.col(0).truncate().normalize_or_zero();
    let col1 = m.col(1).truncate().normalize_or_zero();
    let col2 = m.col(2).truncate().normalize_or_zero();
    Quat::from_mat3(&glam::Mat3::from_cols(col0, col1, col2))
}

// ---------------------------------------------------------------------------
// Two-Bone IK (analytical)
// ---------------------------------------------------------------------------

/// Analytical two-bone IK solver (e.g. arm or leg chains).
///
/// Solves for the joint rotations of a three-joint chain (`root_bone` ->
/// `mid_bone` -> `tip_bone`) so that the tip reaches `target`. The `pole`
/// vector controls the plane in which the mid joint bends (e.g. elbow or knee
/// direction). `weight` blends between the original pose (0.0) and the solved
/// pose (1.0).
#[allow(clippy::too_many_arguments)]
pub fn solve_two_bone_ik(
    skeleton: &Skeleton,
    pose: &mut PoseBuffer,
    root_bone: u16,
    mid_bone: u16,
    tip_bone: u16,
    target: Vec3,
    pole: Vec3,
    weight: f32,
) {
    let weight = weight.clamp(0.0, 1.0);
    if weight < 1e-6 {
        return;
    }

    // Snapshot original transforms for blending.
    let orig_root = pose.transforms[root_bone as usize];
    let orig_mid = pose.transforms[mid_bone as usize];

    // 1. Compute model-space transforms.
    let model = compute_model_transforms(skeleton, pose);

    let root_pos = position_from_mat4(&model[root_bone as usize]);
    let mid_pos = position_from_mat4(&model[mid_bone as usize]);
    let tip_pos = position_from_mat4(&model[tip_bone as usize]);

    // 2. Compute chain lengths.
    let upper_len = (mid_pos - root_pos).length();
    let lower_len = (tip_pos - mid_pos).length();

    if upper_len < 1e-8 || lower_len < 1e-8 {
        return;
    }

    // 3. Clamp target distance to reachable range.
    let to_target = target - root_pos;
    let target_dist = to_target.length().max(1e-8);
    let min_reach = (upper_len - lower_len).abs();
    let max_reach = upper_len + lower_len;
    let clamped_dist = target_dist.clamp(min_reach + 1e-5, max_reach - 1e-5);

    let aim_dir = to_target / target_dist;
    let clamped_target = root_pos + aim_dir * clamped_dist;

    // Angle at root (between chain direction and upper bone).
    let cos_root = ((upper_len * upper_len + clamped_dist * clamped_dist - lower_len * lower_len)
        / (2.0 * upper_len * clamped_dist))
        .clamp(-1.0, 1.0);

    // 4. Determine the plane normal from the pole vector.
    let chain_dir = (clamped_target - root_pos).normalize_or_zero();
    let to_pole = pole - root_pos;
    let pole_on_plane = (to_pole - chain_dir * to_pole.dot(chain_dir)).normalize_or_zero();

    // If the pole vector is degenerate, fall back to the current mid direction.
    let bend_normal = if pole_on_plane.length_squared() < 1e-6 {
        let current_mid_dir = (mid_pos - root_pos).normalize_or_zero();
        let fallback = current_mid_dir - chain_dir * current_mid_dir.dot(chain_dir);
        fallback.normalize_or_zero()
    } else {
        pole_on_plane
    };

    // 5. Compute desired joint positions.
    let root_angle = cos_root.acos();
    let desired_mid = root_pos
        + (Quat::from_axis_angle(chain_dir.cross(bend_normal).normalize_or_zero(), root_angle)
            * chain_dir)
            * upper_len;

    // 6. Compute rotations needed to place joints.
    // Root rotation: rotate original (root->mid) direction to desired (root->desired_mid).
    let orig_root_to_mid = (mid_pos - root_pos).normalize_or_zero();
    let new_root_to_mid = (desired_mid - root_pos).normalize_or_zero();
    let root_rot_delta =
        if orig_root_to_mid.length_squared() > 1e-6 && new_root_to_mid.length_squared() > 1e-6 {
            Quat::from_rotation_arc(orig_root_to_mid, new_root_to_mid)
        } else {
            Quat::IDENTITY
        };

    // Mid rotation: rotate original (mid->tip) direction to desired (mid->target).
    let orig_mid_to_tip = (tip_pos - mid_pos).normalize_or_zero();
    let new_mid_to_tip = (clamped_target - desired_mid).normalize_or_zero();
    let mid_rot_delta =
        if orig_mid_to_tip.length_squared() > 1e-6 && new_mid_to_tip.length_squared() > 1e-6 {
            Quat::from_rotation_arc(orig_mid_to_tip, new_mid_to_tip)
        } else {
            Quat::IDENTITY
        };

    // 7. Apply rotations in model space, then convert back to local space.
    let root_parent = skeleton.parent_indices[root_bone as usize];
    let root_parent_model = if root_parent < 0 {
        Mat4::IDENTITY
    } else {
        model[root_parent as usize]
    };

    // New root model = parent * local, where the local rotation is augmented.
    let root_model_rot = rotation_from_model_mat4(&model[root_bone as usize]);
    let new_root_model_rot = root_rot_delta * root_model_rot;
    let new_root_model = Mat4::from_rotation_translation(new_root_model_rot, root_pos);
    let solved_root = model_to_local(&new_root_model, &root_parent_model);

    // For the mid bone, we need the updated root model space.
    let mid_model_rot = rotation_from_model_mat4(&model[mid_bone as usize]);
    let new_mid_model_rot = mid_rot_delta * mid_model_rot;
    let new_mid_model = Mat4::from_rotation_translation(new_mid_model_rot, desired_mid);
    let solved_mid = model_to_local(&new_mid_model, &new_root_model);

    // 8. Blend with original pose.
    let blend_transform = |orig: &BoneTransform, solved: &BoneTransform, w: f32| -> BoneTransform {
        BoneTransform {
            translation: orig.translation.lerp(solved.translation, w),
            rotation: orig.rotation.slerp(solved.rotation, w),
            scale: orig.scale.lerp(solved.scale, w),
        }
    };

    pose.transforms[root_bone as usize] = blend_transform(&orig_root, &solved_root, weight);
    pose.transforms[mid_bone as usize] = blend_transform(&orig_mid, &solved_mid, weight);
}

// ---------------------------------------------------------------------------
// CCD IK (iterative)
// ---------------------------------------------------------------------------

/// Cyclic Coordinate Descent IK solver.
///
/// Iteratively rotates each joint in the `chain` (ordered root to tip) to
/// minimise the distance between the tip and `target`. Stops early when the
/// tip is within `tolerance` of the target or after `max_iterations` passes.
pub fn solve_ccd_ik(
    skeleton: &Skeleton,
    pose: &mut PoseBuffer,
    chain: &[u16],
    target: Vec3,
    max_iterations: u8,
    tolerance: f32,
    weight: f32,
) {
    let weight = weight.clamp(0.0, 1.0);
    if weight < 1e-6 || chain.len() < 2 {
        return;
    }

    // Snapshot original pose for final blending.
    let original: Vec<BoneTransform> = chain.iter().map(|&i| pose.transforms[i as usize]).collect();

    let tip_idx = *chain.last().unwrap();
    let tolerance_sq = tolerance * tolerance;

    for _ in 0..max_iterations {
        // Recompute model transforms once per iteration for convergence check
        // and first joint. Subsequent joints recompute after each adjustment.
        let mut model = compute_model_transforms(skeleton, pose);
        let tip_pos = position_from_mat4(&model[tip_idx as usize]);

        if (tip_pos - target).length_squared() <= tolerance_sq {
            break;
        }

        // Iterate from second-to-last (parent of tip) back to root.
        for j in (0..chain.len() - 1).rev() {
            let bone = chain[j] as usize;

            // Recompute model transforms after previous joint adjustment
            // (skip for the first joint since we already have fresh transforms).
            if j < chain.len() - 2 {
                model = compute_model_transforms(skeleton, pose);
            }
            let joint_pos = position_from_mat4(&model[bone]);
            let tip_pos = position_from_mat4(&model[tip_idx as usize]);

            let to_tip = (tip_pos - joint_pos).normalize_or_zero();
            let to_target = (target - joint_pos).normalize_or_zero();

            if to_tip.length_squared() < 1e-8 || to_target.length_squared() < 1e-8 {
                continue;
            }

            // Rotation that swings the tip towards the target.
            let rot = Quat::from_rotation_arc(to_tip, to_target);

            // Apply rotation in model space, convert back to local.
            let model_rot = rotation_from_model_mat4(&model[bone]);
            let new_model_rot = rot * model_rot;

            let parent_idx = skeleton.parent_indices[bone];
            let parent_model = if parent_idx < 0 {
                Mat4::IDENTITY
            } else {
                model[parent_idx as usize]
            };

            let new_model = Mat4::from_rotation_translation(new_model_rot, joint_pos);
            let local = model_to_local(&new_model, &parent_model);

            pose.transforms[bone].rotation = local.rotation;
        }
    }

    // Blend solved pose with original.
    if weight < 1.0 - 1e-6 {
        for (k, &bone_idx) in chain.iter().enumerate() {
            let i = bone_idx as usize;
            pose.transforms[i] = BoneTransform {
                translation: original[k]
                    .translation
                    .lerp(pose.transforms[i].translation, weight),
                rotation: original[k]
                    .rotation
                    .slerp(pose.transforms[i].rotation, weight),
                scale: original[k].scale.lerp(pose.transforms[i].scale, weight),
            };
        }
    }
}

// ---------------------------------------------------------------------------
// FABRIK (Forward And Backward Reaching Inverse Kinematics)
// ---------------------------------------------------------------------------

/// FABRIK solver: a heuristic position-based IK algorithm.
///
/// Performs alternating forward and backward passes to move joints in `chain`
/// (ordered root to tip) so the tip reaches `target`, maintaining bone lengths.
/// Converges when the tip is within `tolerance` or after `max_iterations`.
pub fn solve_fabrik(
    skeleton: &Skeleton,
    pose: &mut PoseBuffer,
    chain: &[u16],
    target: Vec3,
    max_iterations: u8,
    tolerance: f32,
    weight: f32,
) {
    let weight = weight.clamp(0.0, 1.0);
    if weight < 1e-6 || chain.len() < 2 {
        return;
    }

    // Snapshot originals for blending.
    let original: Vec<BoneTransform> = chain.iter().map(|&i| pose.transforms[i as usize]).collect();

    // Compute initial model-space positions and bone lengths.
    let model = compute_model_transforms(skeleton, pose);
    let mut positions: Vec<Vec3> = chain
        .iter()
        .map(|&i| position_from_mat4(&model[i as usize]))
        .collect();

    let n = positions.len();
    let mut lengths = Vec::with_capacity(n - 1);
    for i in 0..n - 1 {
        lengths.push((positions[i + 1] - positions[i]).length());
    }

    let root_pos = positions[0];
    let tolerance_sq = tolerance * tolerance;

    // Check total reach.
    let total_reach: f32 = lengths.iter().sum();
    let to_target_dist = (target - root_pos).length();
    let effective_target = if to_target_dist > total_reach {
        // Target unreachable: stretch towards it.
        let dir = (target - root_pos).normalize_or_zero();
        root_pos + dir * (total_reach - 1e-5)
    } else {
        target
    };

    for _ in 0..max_iterations {
        if (positions[n - 1] - effective_target).length_squared() <= tolerance_sq {
            break;
        }

        // Forward pass: set tip to target, adjust backwards.
        positions[n - 1] = effective_target;
        for i in (0..n - 1).rev() {
            let dir = (positions[i] - positions[i + 1]).normalize_or_zero();
            positions[i] = positions[i + 1] + dir * lengths[i];
        }

        // Backward pass: pin root, adjust forwards.
        positions[0] = root_pos;
        for i in 0..n - 1 {
            let dir = (positions[i + 1] - positions[i]).normalize_or_zero();
            positions[i + 1] = positions[i] + dir * lengths[i];
        }
    }

    // Convert solved positions back to rotations.
    // For each joint (except the last), compute the rotation that swings its
    // child from the original direction to the solved direction.
    let orig_model = compute_model_transforms(skeleton, pose);

    for i in 0..n - 1 {
        let bone = chain[i] as usize;

        let orig_child_pos = position_from_mat4(&orig_model[chain[i + 1] as usize]);
        let orig_joint_pos = position_from_mat4(&orig_model[bone]);

        let orig_dir = (orig_child_pos - orig_joint_pos).normalize_or_zero();
        let new_dir = (positions[i + 1] - positions[i]).normalize_or_zero();

        if orig_dir.length_squared() < 1e-8 || new_dir.length_squared() < 1e-8 {
            continue;
        }

        let rot = Quat::from_rotation_arc(orig_dir, new_dir);

        // Apply model-space rotation delta, convert to local.
        let model_rot = rotation_from_model_mat4(&orig_model[bone]);
        let new_model_rot = rot * model_rot;

        let parent_idx = skeleton.parent_indices[bone];
        let parent_model = if parent_idx < 0 {
            Mat4::IDENTITY
        } else {
            orig_model[parent_idx as usize]
        };

        let new_model =
            Mat4::from_rotation_translation(new_model_rot, position_from_mat4(&orig_model[bone]));
        let local = model_to_local(&new_model, &parent_model);

        pose.transforms[bone].rotation = local.rotation;
    }

    // Blend solved pose with original.
    if weight < 1.0 - 1e-6 {
        for (k, &bone_idx) in chain.iter().enumerate() {
            let i = bone_idx as usize;
            pose.transforms[i] = BoneTransform {
                translation: original[k]
                    .translation
                    .lerp(pose.transforms[i].translation, weight),
                rotation: original[k]
                    .rotation
                    .slerp(pose.transforms[i].rotation, weight),
                scale: original[k].scale.lerp(pose.transforms[i].scale, weight),
            };
        }
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pose::PoseBuffer;
    use crate::skeleton::Skeleton;

    /// Build a simple 3-bone chain along the Y axis:
    /// bone 0 at origin, bone 1 at (0,1,0), bone 2 at (0,2,0).
    fn make_chain_skeleton() -> (Skeleton, PoseBuffer) {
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
        let skel = Skeleton::new(
            vec!["Root".into(), "Mid".into(), "Tip".into()],
            vec![-1, 0, 1],
            rest.clone(),
            vec![Mat4::IDENTITY; 3],
        );
        let pose = PoseBuffer { transforms: rest };
        (skel, pose)
    }

    #[test]
    fn test_two_bone_ik_at_rest() {
        let (skel, mut pose) = make_chain_skeleton();
        let orig = pose.transforms.clone();

        // Target is already at the tip position (0, 2, 0).
        solve_two_bone_ik(
            &skel,
            &mut pose,
            0,
            1,
            2,
            Vec3::new(0.0, 2.0, 0.0),
            Vec3::new(0.0, 1.0, 1.0),
            1.0,
        );

        // Rotations should be (approximately) unchanged.
        for (i, orig_t) in orig.iter().enumerate().take(2) {
            let dot = pose.transforms[i].rotation.dot(orig_t.rotation).abs();
            assert!(
                dot > 0.99,
                "bone {i} rotation changed unexpectedly: dot = {dot}"
            );
        }
    }

    #[test]
    fn test_two_bone_ik_reach_clamp() {
        let (skel, mut pose) = make_chain_skeleton();

        // Target far beyond max reach (upper=1, lower=1, max=2).
        solve_two_bone_ik(
            &skel,
            &mut pose,
            0,
            1,
            2,
            Vec3::new(0.0, 100.0, 0.0),
            Vec3::new(0.0, 1.0, 1.0),
            1.0,
        );

        // After solving, tip should be near max reach distance from root.
        let model = compute_model_transforms(&skel, &pose);
        let root_pos = position_from_mat4(&model[0]);
        let tip_pos = position_from_mat4(&model[2]);
        let dist = (tip_pos - root_pos).length();

        assert!(dist > 1.8, "tip should be near max reach (2.0), got {dist}");
    }

    #[test]
    fn test_ccd_converges() {
        let (skel, mut pose) = make_chain_skeleton();
        let target = Vec3::new(1.0, 1.0, 0.0);

        solve_ccd_ik(&skel, &mut pose, &[0, 1, 2], target, 20, 0.01, 1.0);

        let model = compute_model_transforms(&skel, &pose);
        let tip_pos = position_from_mat4(&model[2]);
        let error = (tip_pos - target).length();

        assert!(
            error < 0.1,
            "CCD should converge near target, got error = {error}"
        );
    }

    #[test]
    fn test_fabrik_converges() {
        let (skel, mut pose) = make_chain_skeleton();
        let target = Vec3::new(1.0, 1.0, 0.0);

        solve_fabrik(&skel, &mut pose, &[0, 1, 2], target, 20, 0.01, 1.0);

        let model = compute_model_transforms(&skel, &pose);
        let tip_pos = position_from_mat4(&model[2]);
        let error = (tip_pos - target).length();

        assert!(
            error < 0.1,
            "FABRIK should converge near target, got error = {error}"
        );
    }
}
