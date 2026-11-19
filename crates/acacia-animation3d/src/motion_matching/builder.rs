//! Motion database builder: sample resolved clips into a MotionDatabase.

use std::sync::Arc;

use acacia_core::{Asset, AssetId};
use serde::{Deserialize, Serialize};

use crate::clip::AnimationClip3D;
use crate::clip_source::{ClipSampleError, ClipSamplingScratch, ClipSource, LoadedClipSource};
use crate::motion_matching::database::{MotionDatabase, TagMask};
use crate::motion_matching::features::{FeatureWeights, MotionFeatureSchema, TrajectoryPoint};
use crate::motion_matching::source::MOTION_DATABASE_SOURCE_SCHEMA;
use crate::pose::PoseBuffer;
use crate::skeleton::Skeleton;

/// Revision of what the builder bakes. Import actions name it, so bump it
/// whenever the same inputs would bake different bytes.
pub const BUILDER_VERSION: u32 = 1;

/// Feature settings of a database bake, as authored in its source.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MotionDatabaseBuildConfig {
    /// Sample rate in Hz.
    pub sample_rate: f32,
    /// Names of the bones contributing a character-space position and velocity.
    pub pose_bones: Vec<String>,
    /// Seconds ahead of each frame for the trajectory samples.
    pub trajectory_times: Vec<f32>,
    pub weights: FeatureWeights,
}

/// Build a MotionDatabase by sampling clips bound to `skeleton`.
///
/// Each clip pairs the reference the database stores with its loaded assets.
/// A frame's previous pose is sampled one step earlier through the clip's own
/// time wrapping, so a looping clip's first frame sees its last one. Trajectory
/// samples past the end of a non-looping clip stop at its last root position.
pub fn build_database(
    skeleton_id: AssetId,
    skeleton: &Skeleton,
    clips: &[(ClipSource, LoadedClipSource)],
    config: &MotionDatabaseBuildConfig,
) -> Result<MotionDatabase, MotionDatabaseBuildError> {
    if skeleton.bone_count == 0 || skeleton.validate().is_err() {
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
    let pose_bones = config
        .pose_bones
        .iter()
        .map(|name| bone_index(skeleton, name))
        .collect::<Result<_, _>>()?;
    let schema = MotionFeatureSchema::new(
        skeleton_id,
        skeleton,
        pose_bones,
        config.trajectory_times.clone(),
        config.weights,
    )
    .map_err(MotionDatabaseBuildError::InvalidConfig)?;
    let sample_rate = config.sample_rate;
    let dt = 1.0 / sample_rate;
    let mut db = MotionDatabase::new(schema, sample_rate);
    db.clips = clips.iter().map(|(source, _)| *source).collect();
    let mut features = Vec::new();
    let mut trajectory = Vec::with_capacity(db.schema.trajectory_times.len());
    let mut scratch = ClipSamplingScratch::default();
    // One identity for the whole bake, so each retarget map binds once.
    let target = Arc::new(skeleton.clone());

    for (clip_index, (source, loaded)) in clips.iter().enumerate() {
        let clip_error = |error| MotionDatabaseBuildError::Clip {
            clip: source.clip_id,
            error,
        };
        source.validate().map_err(clip_error)?;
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
            let pose = sample_pose(&target, loaded, time, &mut scratch).map_err(clip_error)?;
            let previous =
                sample_pose(&target, loaded, time - dt, &mut scratch).map_err(clip_error)?;
            trajectory.clear();
            for &offset in &db.schema.trajectory_times {
                let delta = loaded
                    .root_motion_delta(time, time + offset)
                    .map_err(clip_error)?;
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
    #[error(
        "authored source must declare type = \"{type_name}\" and schema = \"{schema}\"",
        type_name = MotionDatabase::TYPE_NAME,
        schema = MOTION_DATABASE_SOURCE_SCHEMA
    )]
    Header,
    #[error("pose bone '{0}' is not in the skeleton")]
    MissingBone(String),
    #[error("pose bone '{0}' names more than one bone of the skeleton")]
    AmbiguousBone(String),
    #[error("clip {clip}: {error}")]
    Clip {
        clip: AssetId,
        #[source]
        error: ClipSampleError,
    },
}

fn bone_index(skeleton: &Skeleton, name: &str) -> Result<u16, MotionDatabaseBuildError> {
    let mut matches = skeleton
        .bone_names
        .iter()
        .enumerate()
        .filter(|(_, bone)| *bone == name);
    match (matches.next(), matches.next()) {
        (Some((index, _)), None) => Ok(index as u16),
        (None, _) => Err(MotionDatabaseBuildError::MissingBone(name.into())),
        (Some(_), Some(_)) => Err(MotionDatabaseBuildError::AmbiguousBone(name.into())),
    }
}

fn sample_pose(
    skeleton: &Arc<Skeleton>,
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
