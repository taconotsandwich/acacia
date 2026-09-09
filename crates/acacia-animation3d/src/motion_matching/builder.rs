//! Motion database builder: construct MotionDatabase from a set of AnimationClip3D assets.

use acacia_core::AssetId;
use acacia_loader::AssetServer;
use glam::{Mat4, Vec2, Vec3};

use crate::clip::AnimationClip3D;
use crate::clip_source::{ClipSampleError, ClipSamplingScratch, ClipSource, LoadedClipSource};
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
    clips: &[ClipSource],
    server: &AssetServer,
    config: &MotionDatabaseBuildConfig,
) -> Result<MotionDatabase, MotionDatabaseBuildError> {
    let bones = skeleton.bone_count as usize;
    if bones == 0
        || skeleton.rest_pose.len() != bones
        || skeleton.parent_indices.len() != bones
        || !skeleton.validate_parent_ordering()
        || skeleton.parent_indices.iter().any(|parent| *parent < -1)
    {
        return Err(MotionDatabaseBuildError::InvalidConfig(
            "target skeleton has an invalid hierarchy or pose length",
        ));
    }
    if !config.sample_rate.is_finite() || config.sample_rate <= 0.0 {
        return Err(MotionDatabaseBuildError::InvalidConfig(
            "sample rate must be finite and positive",
        ));
    }
    if clips.len() > u16::MAX as usize
        || config
            .pose_joint_indices
            .iter()
            .any(|bone| *bone >= skeleton.bone_count)
    {
        return Err(MotionDatabaseBuildError::InvalidConfig(
            "clip count or pose joint index exceeds its valid range",
        ));
    }
    if config
        .trajectory_time_offsets
        .iter()
        .any(|time| !time.is_finite() || *time < 0.0)
    {
        return Err(MotionDatabaseBuildError::InvalidConfig(
            "trajectory offsets must be finite and non-negative",
        ));
    }
    let loaded = clips
        .iter()
        .map(|clip| clip.resolve(server, skeleton_id))
        .collect::<Result<Vec<_>, _>>()?;
    let sample_rate = config.sample_rate;
    let dt = 1.0 / sample_rate;
    let mut db = MotionDatabase::new(skeleton_id, sample_rate);
    db.clips = clips.to_vec();
    let mut scratch = ClipSamplingScratch::default();

    for (clip_index, loaded) in loaded.iter().enumerate() {
        let clip = &loaded.clip;
        let frames = (f64::from(clip.duration) * f64::from(sample_rate))
            .ceil()
            .max(1.0);
        if !clip.duration.is_finite()
            || clip.duration < 0.0
            || frames > u32::MAX as f64
            || db.pose_features.len() as u64 + frames as u64 > u32::MAX as u64
        {
            return Err(MotionDatabaseBuildError::InvalidConfig(
                "clip duration or total frame count is outside the database range",
            ));
        }
        let frame_count = frames as usize;
        for frame in 0..frame_count {
            let time = (frame as f32 * dt).min(clip.duration.max(0.0));
            let prev_time = (time - dt).max(0.0);

            let pose = sample_pose(skeleton, loaded, time, &mut scratch)?;
            let prev_pose = sample_pose(skeleton, loaded, prev_time, &mut scratch)?;
            let pose_feature = extract_pose_feature(skeleton, &pose, &prev_pose, dt, config);
            let trajectory_feature =
                extract_trajectory_feature(skeleton, loaded, time, config, &mut scratch)?;
            let tag_mask = build_tag_mask(&mut db.tag_names, clip, time, dt);

            db.pose_features.push(pose_feature);
            db.trajectory_features.push(trajectory_feature);
            db.clip_indices.push(clip_index as u16);
            db.clip_times.push(time);
            db.tags.push(tag_mask);
        }
    }

    db.frame_count = db.pose_features.len() as u32;
    Ok(db)
}

#[derive(Debug, thiserror::Error)]
pub enum MotionDatabaseBuildError {
    #[error("invalid motion-database configuration: {0}")]
    InvalidConfig(&'static str),
    #[error(transparent)]
    Clip(#[from] ClipSampleError),
}

fn sample_pose(
    skeleton: &Skeleton,
    clip: &LoadedClipSource,
    time: f32,
    scratch: &mut ClipSamplingScratch,
) -> Result<PoseBuffer, ClipSampleError> {
    let mut pose = PoseBuffer::from_rest_pose(skeleton);
    clip.sample(skeleton, time, &mut pose, scratch)?;
    Ok(pose)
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
    clip: &LoadedClipSource,
    time: f32,
    config: &MotionDatabaseBuildConfig,
    scratch: &mut ClipSamplingScratch,
) -> Result<TrajectoryFeature, ClipSampleError> {
    let mut feature = TrajectoryFeature::default();
    let base_pose = sample_pose(skeleton, clip, time, scratch)?;
    let base_model = compute_model_transforms(skeleton, &base_pose);
    let base_position = model_position(&base_model, 0);

    for (slot, offset) in config.trajectory_time_offsets.iter().enumerate() {
        let future_time = clip.clip.wrap_time(time + *offset);
        let future_pose = sample_pose(skeleton, clip, future_time, scratch)?;
        let future_model = compute_model_transforms(skeleton, &future_pose);
        let future_position = model_position(&future_model, 0);
        let root_delta = clip.root_motion_delta(time, time + *offset)?;
        let local_delta =
            root_delta.translation + root_delta.rotation * (future_position - base_position);
        feature.future_positions[slot] = Vec2::new(local_delta.x, local_delta.z);
        let facing = model_facing_xz(&future_model, 0);
        let facing = root_delta.rotation * Vec3::new(facing.x, 0.0, facing.y);
        feature.future_facings[slot] = Vec2::new(facing.x, facing.z).normalize_or_zero();
    }

    Ok(feature)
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
#[path = "../tests/motion_matching/builder/mod.rs"]
mod tests;
