//! The motion-matching feature schema: what a baked database frame and a
//! runtime query encode, how both are normalized, and the one cost between them.

use std::collections::HashSet;
use std::ops::Range;

use acacia_core::AssetId;
use glam::{Mat4, Vec2, Vec3};
use serde::{Deserialize, Serialize};

use crate::graph::node::MotionMatchConfig;
use crate::pose::PoseBuffer;
use crate::root_motion::RootMotionDelta;
use crate::skeleton::Skeleton;

const GROUPS: usize = 4;

/// Relative weight of each feature group in the matching cost.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FeatureWeights {
    pub pose_positions: f32,
    pub pose_velocities: f32,
    pub trajectory_positions: f32,
    pub trajectory_facings: f32,
}

impl Default for FeatureWeights {
    fn default() -> Self {
        Self {
            pose_positions: 1.0,
            pose_velocities: 1.0,
            trajectory_positions: 1.0,
            trajectory_facings: 1.0,
        }
    }
}

impl FeatureWeights {
    fn to_array(self) -> [f32; GROUPS] {
        [
            self.pose_positions,
            self.pose_velocities,
            self.trajectory_positions,
            self.trajectory_facings,
        ]
    }
}

/// A future character position and facing on the ground plane (XZ), in the
/// character frame at the sampled time. +Z is forward, as root motion and the
/// entity transform both define it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct TrajectoryPoint {
    pub position: Vec2,
    pub facing: Vec2,
}

impl TrajectoryPoint {
    /// Where root motion `delta` takes the character, in the frame it starts from.
    pub fn from_root_motion(delta: RootMotionDelta) -> Self {
        let forward = delta.rotation * Vec3::Z;
        Self {
            position: Vec2::new(delta.translation.x, delta.translation.z),
            facing: Vec2::new(forward.x, forward.z)
                .try_normalize()
                .unwrap_or(Vec2::Y),
        }
    }
}

/// Everything needed to encode a frame or a query the way a database was baked.
///
/// A frame is laid out as pose positions, pose velocities (three values per
/// pose bone each), then trajectory positions and facings (two values per
/// trajectory time each). Each of those four groups has one weight and one
/// normalization scale.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MotionFeatureSchema {
    pub skeleton_id: AssetId,
    /// Hierarchy fingerprint of the skeleton the database was baked against.
    pub skeleton_fingerprint: u64,
    /// Bones contributing a character-space position and velocity.
    pub pose_bones: Vec<u16>,
    /// Seconds ahead of the frame for each trajectory sample.
    pub trajectory_times: Vec<f32>,
    pub weights: FeatureWeights,
    /// Per-dimension mean subtracted before scaling.
    pub mean: Vec<f32>,
    /// One divisor per group, in layout order.
    pub scales: [f32; GROUPS],
}

impl MotionFeatureSchema {
    /// A schema for `skeleton` with identity normalization.
    pub fn new(
        skeleton_id: AssetId,
        skeleton: &Skeleton,
        pose_bones: Vec<u16>,
        trajectory_times: Vec<f32>,
        weights: FeatureWeights,
    ) -> Result<Self, &'static str> {
        let dimension = pose_bones.len() * 6 + trajectory_times.len() * 4;
        let schema = Self {
            skeleton_id,
            skeleton_fingerprint: crate::retarget::skeleton_signature(skeleton),
            pose_bones,
            trajectory_times,
            weights,
            mean: vec![0.0; dimension],
            scales: [1.0; GROUPS],
        };
        if !schema.bones_fit(skeleton) {
            return Err("pose bone index exceeds the skeleton");
        }
        schema.validate()?;
        Ok(schema)
    }

    pub fn dimension(&self) -> usize {
        self.pose_bones.len() * 6 + self.trajectory_times.len() * 4
    }

    pub fn validate(&self) -> Result<(), &'static str> {
        if self.dimension() == 0 {
            return Err("the feature schema has no pose bones or trajectory times");
        }
        let mut bones = HashSet::new();
        if !self.pose_bones.iter().all(|bone| bones.insert(*bone)) {
            return Err("pose bones must be unique");
        }
        let mut previous = 0.0;
        for &time in &self.trajectory_times {
            if !time.is_finite() || time <= previous {
                return Err("trajectory times must be finite, positive and strictly increasing");
            }
            previous = time;
        }
        if self
            .weights
            .to_array()
            .iter()
            .any(|weight| !weight.is_finite() || *weight < 0.0)
        {
            return Err("feature weights must be finite and non-negative");
        }
        if self.mean.len() != self.dimension()
            || self.mean.iter().any(|mean| !mean.is_finite())
            || self
                .scales
                .iter()
                .any(|scale| !scale.is_finite() || *scale <= 0.0)
        {
            return Err("feature normalization does not match the schema");
        }
        Ok(())
    }

    /// Whether the database can be evaluated on `skeleton`, the animator's full skeleton.
    pub fn matches(&self, skeleton: &Skeleton) -> bool {
        self.skeleton_fingerprint == crate::retarget::skeleton_signature(skeleton)
            && self.bones_fit(skeleton)
    }

    /// Normalized features of one pose and trajectory. `pose` and `previous`
    /// are local transforms of `skeleton`; velocities are zero without a
    /// previous pose.
    pub fn encode(
        &self,
        skeleton: &Skeleton,
        pose: &PoseBuffer,
        previous: Option<&PoseBuffer>,
        dt: f32,
        trajectory: &[TrajectoryPoint],
    ) -> Vec<f32> {
        let mut features = Vec::with_capacity(self.dimension());
        self.extract(skeleton, pose, previous, dt, trajectory, &mut features);
        self.normalize(&mut features);
        features
    }

    /// Weighted squared distance between two encoded vectors, or `None` when
    /// either does not have this schema's dimension.
    pub fn cost(&self, query: &[f32], frame: &[f32], config: &MotionMatchConfig) -> Option<f32> {
        Some(self.group_costs(query, frame, config)?.into_iter().sum())
    }

    /// The [`cost`](Self::cost) of each feature group, in the order pose
    /// positions, pose velocities, trajectory positions and trajectory
    /// facings, or `None` when either vector does not have this schema's
    /// dimension. Summed in order they are the cost, bit for bit.
    pub fn group_costs(
        &self,
        query: &[f32],
        frame: &[f32],
        config: &MotionMatchConfig,
    ) -> Option<[f32; GROUPS]> {
        let dimension = self.dimension();
        if query.len() != dimension || frame.len() != dimension {
            return None;
        }
        let node = [
            config.pose_weight,
            config.pose_weight,
            config.trajectory_weight,
            config.trajectory_weight,
        ];
        let mut costs = [0.0; GROUPS];
        let groups = self.groups().into_iter().zip(self.weights.to_array());
        for ((cost, (range, weight)), node) in costs.iter_mut().zip(groups).zip(node) {
            let distance: f32 = query[range.clone()]
                .iter()
                .zip(&frame[range])
                .map(|(a, b)| (a - b) * (a - b))
                .sum();
            *cost = weight * node * distance;
        }
        Some(costs)
    }

    /// Append the unnormalized features of one frame to `out`.
    pub(crate) fn extract(
        &self,
        skeleton: &Skeleton,
        pose: &PoseBuffer,
        previous: Option<&PoseBuffer>,
        dt: f32,
        trajectory: &[TrajectoryPoint],
        out: &mut Vec<f32>,
    ) {
        debug_assert_eq!(trajectory.len(), self.trajectory_times.len());
        let mut model = Vec::new();
        let positions = self.bone_positions(skeleton, pose, &mut model);
        out.extend(positions.iter().flat_map(|position| position.to_array()));
        match previous.filter(|_| dt > 0.0) {
            Some(previous) => {
                let previous = self.bone_positions(skeleton, previous, &mut model);
                out.extend(
                    positions
                        .iter()
                        .zip(&previous)
                        .flat_map(|(position, previous)| ((*position - *previous) / dt).to_array()),
                );
            }
            None => out.resize(out.len() + positions.len() * 3, 0.0),
        }
        out.extend(
            trajectory
                .iter()
                .flat_map(|point| point.position.to_array()),
        );
        out.extend(trajectory.iter().flat_map(|point| point.facing.to_array()));
    }

    /// Fit the normalization to frame-major raw `features` and normalize them in place.
    #[cfg(feature = "authoring")]
    pub(crate) fn fit_normalization(&mut self, features: &mut [f32]) {
        /// A group whose standard deviation is at or below this keeps scale 1.
        const ZERO_SPREAD: f32 = 1e-6;
        let dimension = self.dimension();
        let frames = features.len() / dimension;
        let mut mean = vec![0.0_f64; dimension];
        for frame in features.chunks_exact(dimension) {
            for (sum, value) in mean.iter_mut().zip(frame) {
                *sum += f64::from(*value);
            }
        }
        for sum in &mut mean {
            *sum /= frames.max(1) as f64;
        }
        let groups = self.groups();
        for (scale, range) in self.scales.iter_mut().zip(groups) {
            let mut squares = 0.0;
            for frame in features.chunks_exact(dimension) {
                for index in range.clone() {
                    squares += (f64::from(frame[index]) - mean[index]).powi(2);
                }
            }
            let deviation = (squares / (frames * range.len()).max(1) as f64).sqrt() as f32;
            *scale = if deviation > ZERO_SPREAD {
                deviation
            } else {
                1.0
            };
        }
        self.mean = mean.into_iter().map(|mean| mean as f32).collect();
        for frame in features.chunks_exact_mut(dimension) {
            self.normalize(frame);
        }
    }

    fn normalize(&self, features: &mut [f32]) {
        let scales = self
            .groups()
            .into_iter()
            .zip(self.scales)
            .flat_map(|(range, scale)| std::iter::repeat_n(scale, range.len()));
        for ((value, mean), scale) in features.iter_mut().zip(&self.mean).zip(scales) {
            *value = (*value - mean) / scale;
        }
    }

    fn groups(&self) -> [Range<usize>; GROUPS] {
        let pose = self.pose_bones.len() * 3;
        let trajectory = self.trajectory_times.len() * 2;
        let facings = 2 * pose + trajectory;
        [
            0..pose,
            pose..2 * pose,
            2 * pose..facings,
            facings..facings + trajectory,
        ]
    }

    fn bones_fit(&self, skeleton: &Skeleton) -> bool {
        self.pose_bones
            .iter()
            .all(|bone| *bone < skeleton.bone_count)
    }

    fn bone_positions(
        &self,
        skeleton: &Skeleton,
        pose: &PoseBuffer,
        model: &mut Vec<Mat4>,
    ) -> Vec<Vec3> {
        crate::skinning::compute_model_space_into(skeleton, &pose.transforms, model);
        self.pose_bones
            .iter()
            .map(|&bone| {
                model
                    .get(bone as usize)
                    .map_or(Vec3::ZERO, |matrix| matrix.w_axis.truncate())
            })
            .collect()
    }
}

#[cfg(test)]
#[path = "../tests/motion_matching/features/mod.rs"]
mod tests;
