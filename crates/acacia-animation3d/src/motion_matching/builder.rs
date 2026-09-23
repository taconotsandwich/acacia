//! Motion database builder: construct MotionDatabase from a set of AnimationClip3D assets.

use acacia_core::AssetId;
use acacia_loader::AssetServer;

use crate::clip::AnimationClip3D;
use crate::clip_source::{ClipSampleError, ClipSamplingScratch, ClipSource, LoadedClipSource};
use crate::motion_matching::database::{MotionDatabase, TagMask};
use crate::motion_matching::features::{FeatureWeights, MotionFeatureSchema, TrajectoryPoint};
use crate::pose::PoseBuffer;
use crate::skeleton::Skeleton;

/// Configuration for database building.
#[derive(Debug, Clone)]
pub struct MotionDatabaseBuildConfig {
    /// Sample rate in Hz.
    pub sample_rate: f32,
    /// Bones contributing a character-space position and velocity.
    pub pose_bones: Vec<u16>,
    /// Seconds ahead of each frame for the trajectory samples.
    pub trajectory_times: Vec<f32>,
    pub weights: FeatureWeights,
}

impl Default for MotionDatabaseBuildConfig {
    fn default() -> Self {
        Self {
            sample_rate: 30.0,
            pose_bones: vec![0, 1, 2, 3, 4, 5],
            trajectory_times: vec![0.2, 0.4, 0.6, 1.0],
            weights: FeatureWeights::default(),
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
    if clips.len() > u16::MAX as usize {
        return Err(MotionDatabaseBuildError::InvalidConfig(
            "clip count exceeds the database range",
        ));
    }
    let schema = MotionFeatureSchema::new(
        skeleton_id,
        skeleton,
        config.pose_bones.clone(),
        config.trajectory_times.clone(),
        config.weights,
    )
    .map_err(MotionDatabaseBuildError::InvalidConfig)?;
    let loaded = clips
        .iter()
        .map(|clip| clip.resolve(server, skeleton_id))
        .collect::<Result<Vec<_>, _>>()?;
    let sample_rate = config.sample_rate;
    let dt = 1.0 / sample_rate;
    let mut db = MotionDatabase::new(schema, sample_rate);
    db.clips = clips.to_vec();
    let mut features = Vec::new();
    let mut trajectory = Vec::with_capacity(db.schema.trajectory_times.len());
    let mut scratch = ClipSamplingScratch::default();

    for (clip_index, loaded) in loaded.iter().enumerate() {
        let clip = &loaded.clip;
        let frames = (f64::from(clip.duration) * f64::from(sample_rate))
            .ceil()
            .max(1.0);
        if !clip.duration.is_finite()
            || clip.duration < 0.0
            || frames > u32::MAX as f64
            || db.clip_times.len() as u64 + frames as u64 > u32::MAX as u64
        {
            return Err(MotionDatabaseBuildError::InvalidConfig(
                "clip duration or total frame count is outside the database range",
            ));
        }
        for frame in 0..frames as usize {
            let time = (frame as f32 * dt).min(clip.duration.max(0.0));
            let pose = sample_pose(skeleton, loaded, time, &mut scratch)?;
            let previous = sample_pose(skeleton, loaded, (time - dt).max(0.0), &mut scratch)?;
            trajectory.clear();
            for &offset in &db.schema.trajectory_times {
                let delta = loaded.root_motion_delta(time, time + offset)?;
                trajectory.push(TrajectoryPoint::from_root_motion(delta));
            }
            db.schema.extract(
                skeleton,
                &pose,
                Some(&previous),
                dt,
                &trajectory,
                &mut features,
            );
            db.tags
                .push(build_tag_mask(&mut db.tag_names, clip, time, dt));
            db.clip_indices.push(clip_index as u16);
            db.clip_times.push(time);
        }
    }

    db.schema.fit_normalization(&mut features);
    db.features = features;
    db.frame_count = db.clip_times.len() as u32;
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
