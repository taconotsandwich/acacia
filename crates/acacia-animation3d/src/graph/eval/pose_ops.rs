use glam::{Mat3, Mat4, Quat, Vec2, Vec3};

use crate::graph::node::{
    FootPlacementConfig, LOOK_AT_BONE_STATE_BYTES, LookAtConfig, MirrorAxis, MirrorMapping,
    MotionMatchConfig,
};
use crate::graph::parameter::AnimationParameters;
#[cfg(feature = "physics")]
use crate::ik;
use crate::motion_matching::features::MotionFeatureSchema;
use crate::motion_matching::trajectory::{Steering, entity_trajectory};
use crate::pose::PoseBuffer;
use crate::skeleton::{BoneTransform, Skeleton};

use super::EvalContext;
use super::state_blob::{read_f32, write_f32};

const LOOK_AT_SETTLE_ROTATION_DISTANCE_SQUARED: f32 = 1e-8;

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

/// The motion-matching query for `schema`: the schema bones of `pose` (with
/// velocities against `previous_pose`) and the entity's trajectory, extrapolated
/// or steered by the node's parameters, encoded exactly as the database frames
/// were baked.
pub(super) fn motion_query(
    ctx: &EvalContext,
    schema: &MotionFeatureSchema,
    config: &MotionMatchConfig,
    params: &AnimationParameters,
    pose: &PoseBuffer,
    previous_pose: Option<&PoseBuffer>,
    previous_global: Option<Mat4>,
) -> Vec<f32> {
    let trajectory = entity_trajectory(
        &schema.trajectory_times,
        ctx.entity_global,
        previous_global,
        ctx.delta_time,
        steering(ctx, config, params),
    );
    let pose = ctx.full_pose(pose);
    let previous_pose = previous_pose.map(|pose| ctx.full_pose(pose));
    schema.encode(
        ctx.full_skeleton(),
        &pose,
        previous_pose.as_deref(),
        ctx.delta_time,
        &trajectory,
    )
}

/// The node's desired velocity and facing, from world space into the current
/// entity frame; world space stands in for the entity frame without a transform.
fn steering(
    ctx: &EvalContext,
    config: &MotionMatchConfig,
    params: &AnimationParameters,
) -> Option<Steering> {
    if config.desired_velocity_param.is_none() && config.desired_facing_param.is_none() {
        return None;
    }
    let to_entity = ctx.entity_global.map_or(Quat::IDENTITY, |global| {
        global.to_scale_rotation_translation().1.inverse()
    });
    let read = |param: Option<u16>| {
        param.map(|index| {
            let world = params.vec3(index);
            let local = to_entity * Vec3::new(world.x, 0.0, world.z);
            Vec2::new(local.x, local.z)
        })
    };
    Some(Steering {
        velocity: read(config.desired_velocity_param),
        facing: read(config.desired_facing_param),
        half_life: config.steering_half_life,
    })
}

fn position_from_mat4(matrix: &Mat4) -> Vec3 {
    matrix.w_axis.truncate()
}

fn rotation_from_model_mat4(matrix: &Mat4) -> Quat {
    let col0 = matrix.x_axis.truncate().normalize_or_zero();
    let col1 = matrix.y_axis.truncate().normalize_or_zero();
    let col2 = matrix.z_axis.truncate().normalize_or_zero();
    Quat::from_mat3(&Mat3::from_cols(col0, col1, col2))
}

fn model_to_local(model: &Mat4, parent_model: &Mat4) -> BoneTransform {
    BoneTransform::from_mat4(&(parent_model.inverse() * *model))
}

fn set_bone_model_rotation(
    skeleton: &Skeleton,
    pose: &mut PoseBuffer,
    bone_index: usize,
    model_space: &[Mat4],
    model_rotation: Quat,
) {
    let parent_index = skeleton.parent_indices[bone_index];
    let parent_model = if parent_index < 0 {
        Mat4::IDENTITY
    } else {
        model_space[parent_index as usize]
    };
    let model_position = position_from_mat4(&model_space[bone_index]);
    let model = Mat4::from_rotation_translation(model_rotation, model_position);
    let local = model_to_local(&model, &parent_model);
    pose.transforms[bone_index].rotation = local.rotation;
}

fn mirror_reflection(axis: MirrorAxis) -> Mat3 {
    match axis {
        MirrorAxis::X => Mat3::from_diagonal(Vec3::new(-1.0, 1.0, 1.0)),
        MirrorAxis::Y => Mat3::from_diagonal(Vec3::new(1.0, -1.0, 1.0)),
        MirrorAxis::Z => Mat3::from_diagonal(Vec3::new(1.0, 1.0, -1.0)),
    }
}

fn mirror_translation(mut translation: Vec3, axis: MirrorAxis) -> Vec3 {
    match axis {
        MirrorAxis::X => translation.x = -translation.x,
        MirrorAxis::Y => translation.y = -translation.y,
        MirrorAxis::Z => translation.z = -translation.z,
    }
    translation
}

fn mirror_transform(transform: BoneTransform, axis: MirrorAxis) -> BoneTransform {
    let reflection = mirror_reflection(axis);
    let rotation_matrix = Mat3::from_quat(transform.rotation);
    let mirrored_rotation = reflection * rotation_matrix * reflection;
    BoneTransform {
        translation: mirror_translation(transform.translation, axis),
        rotation: Quat::from_mat3(&mirrored_rotation).normalize(),
        scale: transform.scale,
    }
}

pub(super) fn apply_mirror_mapping(
    input: &PoseBuffer,
    mapping: &MirrorMapping,
    output: &mut PoseBuffer,
    ctx: &EvalContext<'_>,
) {
    let len = output.transforms.len().min(input.transforms.len());
    output.transforms[..len].copy_from_slice(&input.transforms[..len]);

    for &(left, right) in &mapping.bone_pairs {
        let (Some(left), Some(right)) = (ctx.bone_index(left), ctx.bone_index(right)) else {
            continue;
        };
        let left = left as usize;
        let right = right as usize;
        if left >= len || right >= len {
            continue;
        }
        output.transforms[left] = mirror_transform(input.transforms[right], mapping.mirror_axis);
        output.transforms[right] = mirror_transform(input.transforms[left], mapping.mirror_axis);
    }

    for &center in &mapping.center_bones {
        let Some(center) = ctx.bone_index(center) else {
            continue;
        };
        let center = center as usize;
        if center < len {
            output.transforms[center] =
                mirror_transform(input.transforms[center], mapping.mirror_axis);
        }
    }
}

pub(super) fn apply_look_at(
    pose: &mut PoseBuffer,
    config: &LookAtConfig,
    target: Vec3,
    state: &mut [u8],
    state_offset: u32,
    ctx: &EvalContext<'_>,
) {
    if config.bone_chain.is_empty() {
        return;
    }

    let skeleton = ctx.skeleton;
    let horizontal_limit = config.clamp_horizontal.max(0.0).to_radians();
    let vertical_limit = config.clamp_vertical.max(0.0).to_radians();
    let response = config.speed.max(0.0);
    let response_alpha = (1.0 - (-response * ctx.delta_time.max(0.0)).exp()).clamp(0.0, 1.0);

    for (chain_index, &bone) in config.bone_chain.iter().enumerate() {
        let Some(bone) = ctx.bone_index(bone) else {
            continue;
        };
        let bone_index = bone as usize;
        if bone_index >= skeleton.bone_count as usize || bone_index >= pose.transforms.len() {
            continue;
        }

        let model_space = compute_model_transforms(skeleton, pose);
        let bone_model = model_space[bone_index];
        let position = position_from_mat4(&bone_model);
        let to_target = (target - position).normalize_or_zero();
        let model_rotation = rotation_from_model_mat4(&bone_model);
        let weight = config
            .chain_weights
            .get(chain_index)
            .copied()
            .unwrap_or(1.0)
            .clamp(0.0, 1.0);
        let desired_correction = if to_target.length_squared() < 1e-8 {
            Quat::IDENTITY
        } else {
            let local_target = model_rotation.conjugate() * to_target;
            let horizontal_length = local_target.x.hypot(local_target.z);
            let yaw = local_target
                .x
                .atan2(local_target.z)
                .clamp(-horizontal_limit, horizontal_limit);
            let pitch = (-local_target.y)
                .atan2(horizontal_length)
                .clamp(-vertical_limit, vertical_limit);
            let correction = Quat::from_rotation_y(yaw) * Quat::from_rotation_x(pitch);
            Quat::IDENTITY.slerp(correction, weight)
        };
        let correction_offset = state_offset + chain_index as u32 * LOOK_AT_BONE_STATE_BYTES;
        let previous_correction = read_look_at_correction(state, correction_offset);
        let interpolated = previous_correction
            .slerp(desired_correction, response_alpha)
            .normalize();
        let correction = if response_alpha > 0.0
            && rotation_distance_squared(interpolated, desired_correction)
                <= LOOK_AT_SETTLE_ROTATION_DISTANCE_SQUARED
        {
            desired_correction
        } else {
            interpolated
        };
        write_look_at_correction(state, correction_offset, correction);
        set_bone_model_rotation(
            skeleton,
            pose,
            bone_index,
            &model_space,
            model_rotation * correction,
        );
    }
}

fn rotation_distance_squared(a: Quat, b: Quat) -> f32 {
    (a - b).length_squared().min((a + b).length_squared())
}

fn read_look_at_correction(state: &[u8], offset: u32) -> Quat {
    let rotation = Quat::from_array([
        read_f32(state, offset),
        read_f32(state, offset + 4),
        read_f32(state, offset + 8),
        read_f32(state, offset + 12),
    ]);
    let length_squared = rotation.length_squared();
    if length_squared.is_finite() && length_squared > 1e-8 {
        rotation.normalize()
    } else {
        Quat::IDENTITY
    }
}

fn write_look_at_correction(state: &mut [u8], offset: u32, rotation: Quat) {
    for (component, component_offset) in rotation.to_array().into_iter().zip([0, 4, 8, 12]) {
        write_f32(state, offset + component_offset, component);
    }
}

#[cfg(not(feature = "physics"))]
pub(super) fn apply_foot_placement(
    _skeleton: &Skeleton,
    _pose: &mut PoseBuffer,
    _config: &FootPlacementConfig,
    _ctx: &EvalContext<'_>,
) {
}

#[cfg(feature = "physics")]
pub(super) fn apply_foot_placement(
    skeleton: &Skeleton,
    pose: &mut PoseBuffer,
    config: &FootPlacementConfig,
    ctx: &EvalContext<'_>,
) {
    let (Some(physics_world), Some(entity_global)) = (ctx.physics_world, ctx.entity_global) else {
        return;
    };

    let local_from_world = entity_global.inverse();
    let solve_foot = |foot_bone: u16, chain: [u16; 3], pose: &mut PoseBuffer| {
        let (Some(foot_bone), Some(root), Some(mid), Some(tip)) = (
            ctx.bone_index(foot_bone),
            ctx.bone_index(chain[0]),
            ctx.bone_index(chain[1]),
            ctx.bone_index(chain[2]),
        ) else {
            return;
        };
        let chain = [root, mid, tip];
        if foot_bone as usize >= skeleton.bone_count as usize {
            return;
        }
        if chain
            .iter()
            .any(|&bone| bone as usize >= skeleton.bone_count as usize)
        {
            return;
        }

        let model_space = compute_model_transforms(skeleton, pose);
        let foot_local = position_from_mat4(&model_space[foot_bone as usize]);
        let origin_local = foot_local + Vec3::Y * config.raycast_height;
        let origin_world = entity_global.transform_point3(origin_local);
        let max_distance = config.raycast_height + config.raycast_distance;

        let Some(hit) = physics_world.raycast(origin_world, -Vec3::Y, max_distance, u32::MAX)
        else {
            return;
        };

        let normal = hit.normal.normalize_or_zero();
        let target_world = hit.point + normal * config.foot_offset;
        let target_local = local_from_world.transform_point3(target_world);
        let current_delta = target_local - foot_local;
        if current_delta.length() > config.max_correction {
            return;
        }

        let pole = target_local + Vec3::Z;
        ik::solve_two_bone_ik(
            skeleton,
            pose,
            chain[0],
            chain[1],
            chain[2],
            target_local,
            pole,
            1.0,
        );
    };

    solve_foot(config.left_foot_bone, config.left_ik_chain, pose);
    solve_foot(config.right_foot_bone, config.right_ik_chain, pose);
}
