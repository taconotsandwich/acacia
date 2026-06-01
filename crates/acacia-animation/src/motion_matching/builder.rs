//! Motion database builder: construct MotionDatabase from a set of AnimationClip3D assets.

use acacia_core::AssetId;
use glam::{Mat4, Vec2, Vec3};

use crate::clip::AnimationClip3D;
use crate::motion_matching::database::{MotionDatabase, PoseFeature, TagMask, TrajectoryFeature};
use crate::pose::PoseBuffer;
use crate::skeleton::Skeleton;

/// Configuration for database building.
#[derive(Debug, Clone)]
pub struct MotionDatabaseBuildConfig {
    /// Sample rate in Hz.
    pub sample_rate: f32,
    /// Which bones to use for pose features.
    pub pose_joint_indices: [u16; 6],
    /// Future sample times for trajectory features.
    pub trajectory_time_offsets: [f32; 4],
}

impl Default for MotionDatabaseBuildConfig {
    fn default() -> Self {
        Self {
            sample_rate: 30.0,
            pose_joint_indices: [0, 1, 2, 3, 4, 5],
            trajectory_time_offsets: [0.2, 0.4, 0.6, 1.0],
        }
    }
}

/// Build a MotionDatabase by sampling concrete clips against a skeleton.
pub fn build_database(
    skeleton_id: AssetId,
    skeleton: &Skeleton,
    clips: &[(AssetId, &AnimationClip3D)],
    config: &MotionDatabaseBuildConfig,
) -> MotionDatabase {
    let sample_rate = config.sample_rate.max(1.0);
    let dt = 1.0 / sample_rate;
    let mut db = MotionDatabase::new(skeleton_id, sample_rate);
    db.clip_ids = clips.iter().map(|(id, _)| *id).collect();

    for (clip_index, (_clip_id, clip)) in clips.iter().enumerate() {
        let frame_count = ((clip.duration.max(0.0) * sample_rate).ceil() as usize).max(1);
        for frame in 0..frame_count {
            let time = (frame as f32 * dt).min(clip.duration.max(0.0));
            let prev_time = (time - dt).max(0.0);

            let pose = sample_pose(skeleton, clip, time);
            let prev_pose = sample_pose(skeleton, clip, prev_time);
            let pose_feature = extract_pose_feature(skeleton, &pose, &prev_pose, dt, config);
            let trajectory_feature = extract_trajectory_feature(skeleton, clip, time, config);
            let tag_mask = build_tag_mask(&mut db.tag_names, clip, time, dt);

            db.pose_features.push(pose_feature);
            db.trajectory_features.push(trajectory_feature);
            db.clip_indices.push(clip_index as u16);
            db.clip_times.push(time);
            db.tags.push(tag_mask);
        }
    }

    db.frame_count = db.pose_features.len() as u32;
    db
}

fn sample_pose(skeleton: &Skeleton, clip: &AnimationClip3D, time: f32) -> PoseBuffer {
    let mut pose = PoseBuffer::from_rest_pose(skeleton);
    clip.sample(time, skeleton, &mut pose);
    pose
}

fn compute_model_transforms(skeleton: &Skeleton, pose: &PoseBuffer) -> Vec<Mat4> {
    let mut model = Vec::with_capacity(skeleton.bone_count as usize);
    for i in 0..skeleton.bone_count as usize {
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

fn model_position(model: &[Mat4], bone_index: u16) -> Vec3 {
    model
        .get(bone_index as usize)
        .map(|matrix| matrix.w_axis.truncate())
        .unwrap_or(Vec3::ZERO)
}

fn model_facing_xz(model: &[Mat4], bone_index: u16) -> Vec2 {
    let Some(matrix) = model.get(bone_index as usize) else {
        return Vec2::Y;
    };
    let forward = matrix.z_axis.truncate().normalize_or_zero();
    let facing = Vec2::new(forward.x, forward.z);
    if facing.length_squared() > 1e-8 {
        facing.normalize()
    } else {
        Vec2::Y
    }
}

fn extract_pose_feature(
    skeleton: &Skeleton,
    pose: &PoseBuffer,
    prev_pose: &PoseBuffer,
    dt: f32,
    config: &MotionDatabaseBuildConfig,
) -> PoseFeature {
    let model = compute_model_transforms(skeleton, pose);
    let prev_model = compute_model_transforms(skeleton, prev_pose);
    let mut feature = PoseFeature::default();

    for (slot, &bone_index) in config.pose_joint_indices.iter().enumerate() {
        let position = model_position(&model, bone_index);
        let prev_position = model_position(&prev_model, bone_index);
        feature.joint_positions[slot] = position;
        feature.joint_velocities[slot] = if dt > 0.0 {
            (position - prev_position) / dt
        } else {
            Vec3::ZERO
        };
    }

    feature
}

fn extract_trajectory_feature(
    skeleton: &Skeleton,
    clip: &AnimationClip3D,
    time: f32,
    config: &MotionDatabaseBuildConfig,
) -> TrajectoryFeature {
    let mut feature = TrajectoryFeature::default();
    let base_pose = sample_pose(skeleton, clip, time);
    let base_model = compute_model_transforms(skeleton, &base_pose);
    let base_position = model_position(&base_model, 0);

    for (slot, offset) in config.trajectory_time_offsets.iter().enumerate() {
        let future_time = clip.wrap_time(time + *offset);
        let future_pose = sample_pose(skeleton, clip, future_time);
        let future_model = compute_model_transforms(skeleton, &future_pose);
        let future_position = model_position(&future_model, 0);
        let local_delta = future_position - base_position;
        feature.future_positions[slot] = Vec2::new(local_delta.x, local_delta.z);
        feature.future_facings[slot] = model_facing_xz(&future_model, 0);
    }

    feature
}

fn build_tag_mask(
    tag_names: &mut Vec<String>,
    clip: &AnimationClip3D,
    time: f32,
    sample_dt: f32,
) -> TagMask {
    let mut mask = 0;
    for tag in &clip.tags {
        let index = match tag_names.iter().position(|name| name == &tag.name) {
            Some(index) => index,
            None if tag_names.len() < 64 => {
                tag_names.push(tag.name.clone());
                tag_names.len() - 1
            }
            None => continue,
        };

        let is_point = (tag.start_time - tag.end_time).abs() < f32::EPSILON;
        let active = if is_point {
            (time - tag.start_time).abs() <= sample_dt * 0.5
        } else {
            tag.start_time <= time && time < tag.end_time
        };
        if active {
            mask |= 1u64 << index;
        }
    }
    mask
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::clip::{BoneTrack, LoopMode};
    use crate::curve::{AnimationCurve, InterpolationMode, Keyframe};
    use crate::skeleton::{BoneTransform, Skeleton};
    use glam::Quat;
    use serde::Serialize;

    fn kf<T: Serialize>(time: f32, value: T) -> Keyframe<T> {
        Keyframe { time, value }
    }

    fn test_skeleton() -> Skeleton {
        Skeleton::new(
            vec!["Root".into(), "Foot".into()],
            vec![-1, 0],
            vec![
                BoneTransform::IDENTITY,
                BoneTransform {
                    translation: Vec3::new(0.0, -1.0, 0.0),
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                },
            ],
            vec![Mat4::IDENTITY; 2],
        )
    }

    fn moving_clip(skeleton_id: AssetId) -> AnimationClip3D {
        let mut clip = AnimationClip3D::new(skeleton_id, 1.0, 30.0);
        clip.loop_mode = LoopMode::Once;
        clip.tracks.push(BoneTrack {
            bone_index: 0,
            translations: AnimationCurve::new(
                vec![kf(0.0, Vec3::ZERO), kf(1.0, Vec3::new(1.0, 0.0, 0.0))],
                InterpolationMode::Linear,
            ),
            rotations: AnimationCurve::new(
                vec![kf(0.0, Quat::IDENTITY), kf(1.0, Quat::IDENTITY)],
                InterpolationMode::Linear,
            ),
            scales: AnimationCurve::new(
                vec![kf(0.0, Vec3::ONE), kf(1.0, Vec3::ONE)],
                InterpolationMode::Linear,
            ),
        });
        clip
    }

    #[test]
    fn test_build_database_samples_clips() {
        let skeleton_id = AssetId::new();
        let skeleton = test_skeleton();
        let clip = moving_clip(skeleton_id);
        let clip_id = AssetId::new();
        let config = MotionDatabaseBuildConfig {
            sample_rate: 2.0,
            pose_joint_indices: [0, 1, 0, 1, 0, 1],
            trajectory_time_offsets: [0.25, 0.5, 0.75, 1.0],
        };

        let db = build_database(skeleton_id, &skeleton, &[(clip_id, &clip)], &config);

        assert_eq!(db.skeleton_id, skeleton_id);
        assert_eq!(db.clip_ids, vec![clip_id]);
        assert_eq!(db.sample_rate, 2.0);
        assert_eq!(db.frame_count, 2);
        assert_eq!(db.pose_features.len(), 2);
        assert_eq!(db.trajectory_features.len(), 2);
        assert_eq!(db.clip_indices, vec![0, 0]);
        assert_eq!(db.clip_times, vec![0.0, 0.5]);
        assert!(
            db.pose_features[1].joint_positions[0].x > db.pose_features[0].joint_positions[0].x
        );
        assert!(db.pose_features[1].joint_velocities[0].x > 0.0);
    }
}
