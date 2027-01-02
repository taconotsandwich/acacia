use acacia_core::engine::EntityBits;
use std::collections::HashMap;
use std::sync::Arc;

use acacia_animation_core::ParameterLayout;
use acacia_animation3d::components::PoseOutput;
use acacia_animation3d::debug::{AnimatorDebug3D, MotionQueryDebug};
use acacia_animation3d::graph::node::{AnimationGraph3D, GraphNode, MOTION_MATCH_STATE_BYTES, MotionMatchConfig};
use acacia_animation3d::systems::evaluation::{
    AnimationEvalOptions, AnimationEvalTargets, evaluate_single_entity_recorded,
};
use acacia_animation3d::{Skeleton3D, SkinningData};
use acacia_core::AssetId;
use acacia_ecs::Entity;
use acacia_loader::AssetServer;
use glam::Vec3;

use super::{MotionDatabase, MotionDatabaseAuthoringError};
use crate::retarget_authoring::{RetargetPoseFrame, RetargetPosePreview, pose_frame};

/// The preview's fixed update, so the same settings always land on the same pose.
const STEP: f32 = 1.0 / 60.0;

/// What a motion match node searches with. The defaults are the node's own.
/// Asynchronous queries are not among them: a preview waits for its results.
#[derive(Debug, Clone, PartialEq)]
pub struct MotionSearchSettings {
    pub pose_weight: f32,
    pub trajectory_weight: f32,
    pub query_rate: u8,
    pub inertialize_duration: f32,
    pub change_threshold: f32,
    pub steering_half_life: f32,
    /// World X and Z. Zero asks the entity to stop.
    pub desired_velocity: [f32; 2],
    /// World X and Z. Zero names no direction.
    pub desired_facing: [f32; 2],
}

impl Default for MotionSearchSettings {
    fn default() -> Self {
        Self {
            pose_weight: 1.0,
            trajectory_weight: 1.0,
            query_rate: 1,
            inertialize_duration: 0.15,
            change_threshold: 0.1,
            steering_half_life: 0.35,
            desired_velocity: [0.0; 2],
            desired_facing: [0.0; 2],
        }
    }
}

impl MotionSearchSettings {
    pub(super) fn validate(&self) -> Result<(), String> {
        for (name, value) in [
            ("Pose weight", self.pose_weight),
            ("Trajectory weight", self.trajectory_weight),
            ("Inertialize duration", self.inertialize_duration),
            ("Change threshold", self.change_threshold),
        ] {
            if !value.is_finite() || value < 0.0 {
                return Err(format!("{name} must be finite and not negative."));
            }
        }
        if self.query_rate == 0 {
            return Err("Query rate must be at least 1.".into());
        }
        if !self.steering_half_life.is_finite() || self.steering_half_life <= 0.0 {
            return Err("Steering half-life must be finite and positive.".into());
        }
        let desired = self.desired_velocity.iter().chain(&self.desired_facing);
        if !desired.into_iter().all(|value| value.is_finite()) {
            return Err("Desired velocity and facing must be finite.".into());
        }
        Ok(())
    }
}

/// The result's clip and where the node stored its cursor.
#[derive(Debug, Clone, PartialEq)]
pub struct MotionDatabasePlayback {
    pub clip_id: AssetId,
    pub clip_index: u16,
    pub cursor: f32,
}

/// A frame the search ranked.
#[derive(Debug, Clone, PartialEq)]
pub struct MotionDatabaseCandidate {
    pub frame: usize,
    pub clip_id: AssetId,
    pub clip_index: u16,
    pub time: f32,
    pub cost: f32,
    /// Pose positions, pose velocities, trajectory positions, trajectory facings.
    pub group_costs: [f32; 4],
}

/// The latest search the playback heard. The first candidate is its result.
#[derive(Debug, Clone, PartialEq)]
pub struct MotionDatabaseQuery {
    pub candidates: Vec<MotionDatabaseCandidate>,
    /// The node switched to the result.
    pub accepted: bool,
    pub seconds_since_query: f32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct MotionDatabasePreviewSnapshot {
    pub time: f32,
    pub duration: f32,
    /// Changes with every replay, unlike the revision of the draft.
    pub revision: u64,
    pub frame_count: u32,
    pub dimension: usize,
    pub playback: Option<MotionDatabasePlayback>,
    pub query: Option<MotionDatabaseQuery>,
    pub pose: Result<RetargetPosePreview, String>,
}

/// Plays a baked draft through the runtime's own node and evaluation on a private
/// animator, so no world and no running game is touched.
pub struct MotionDatabasePlayer {
    server: AssetServer,
    database_id: AssetId,
    skeleton_id: AssetId,
    skeleton: Arc<Skeleton3D>,
    rest: RetargetPoseFrame,
    clips: Vec<AssetId>,
    frame_count: u32,
    dimension: usize,
    duration: f32,
}

impl std::fmt::Debug for MotionDatabasePlayer {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("MotionDatabasePlayer")
            .field("database_id", &self.database_id)
            .field("frame_count", &self.frame_count)
            .finish_non_exhaustive()
    }
}

impl MotionDatabasePlayer {
    /// `server` already holds the clips and retarget maps the database names.
    pub fn new(
        server: AssetServer,
        database: &MotionDatabase,
        skeleton_id: AssetId,
        skeleton: Skeleton3D,
    ) -> Result<Self, MotionDatabaseAuthoringError> {
        let incompatible = MotionDatabaseAuthoringError::Incompatible;
        let database_id = AssetId::new();
        let bytes =
            acacia_animation3d::asset_codec::encode(database).map_err(|error| incompatible(error.to_string()))?;
        server.load_from_bytes::<MotionDatabase>(database_id, &bytes);
        server.process_dependencies();
        for clip in acacia_animation3d::engine::motion_database_clips(database) {
            clip.resolve(&server, skeleton_id)
                .map_err(|error| incompatible(error.to_string()))?;
        }
        let rest = pose_frame(&skeleton, acacia_animation3d::engine::skeleton_rest_pose(&skeleton))
            .map_err(|error| incompatible(error.to_string()))?;
        Ok(Self {
            server,
            database_id,
            skeleton_id,
            skeleton: Arc::new(skeleton),
            rest,
            clips: acacia_animation3d::engine::motion_database_clips(database)
                .iter()
                .map(|clip| clip.clip_id)
                .collect(),
            frame_count: acacia_animation3d::engine::motion_database_frame_count(database),
            dimension: acacia_animation3d::engine::motion_database_schema(database).dimension(),
            duration: acacia_animation3d::engine::motion_database_frame_count(database) as f32
                / acacia_animation3d::engine::motion_database_sample_rate(database),
        })
    }

    /// Replay from the start, whatever was last shown: scrubbing back, or
    /// reaching a time by another path, shows the same pose.
    pub fn show(&mut self, time: f32, settings: &MotionSearchSettings, revision: u64) -> MotionDatabasePreviewSnapshot {
        let time = if time.is_finite() {
            time.clamp(0.0, self.duration)
        } else {
            0.0
        };
        let graph = self.graph(settings);
        let mut animator = acacia_animation3d::engine::animator_new(
            AssetId::NIL,
            acacia_animation3d::engine::graph_state_size(&graph),
            acacia_animation3d::engine::graph_parameter_layout(&graph),
        );
        let mut debug = AnimatorDebug3D::default();
        let mut pose_output = PoseOutput::new(acacia_animation3d::engine::skeleton_bone_count(&self.skeleton));
        let mut skinning = SkinningData { matrices: Vec::new() };
        // This entry point keeps no cache between calls, which drops the record of
        // the last search, so a replay that does not search each frame keeps its own.
        let mut latest: Option<MotionQueryDebug> = None;
        let mut now = 0.0;
        loop {
            let left = time - now;
            let dt = left.min(STEP);
            evaluate_single_entity_recorded(
                &self.skeleton,
                &graph,
                &mut animator,
                AnimationEvalTargets {
                    pose_output: &mut pose_output,
                    skinning: &mut skinning,
                    root_motion: None,
                    morph_weights: None,
                },
                AnimationEvalOptions {
                    dt,
                    asset_server: Some(&self.server),
                },
                Entity::new(0, 1),
                &mut debug,
            );
            let record = debug
                .snapshot()
                .and_then(|snapshot| snapshot.motion_matches.first())
                .and_then(|node| node.query.as_ref());
            match (record, &mut latest) {
                (Some(record), latest) => *latest = Some(record.clone()),
                (None, Some(latest)) => latest.seconds_since_query += dt,
                (None, None) => {}
            }
            now = if dt == left { time } else { now + dt };
            if now >= time {
                break;
            }
        }
        let node = debug.snapshot().and_then(|snapshot| snapshot.motion_matches.first());
        MotionDatabasePreviewSnapshot {
            time,
            duration: self.duration,
            revision,
            frame_count: self.frame_count,
            dimension: self.dimension,
            playback: node.map(|node| MotionDatabasePlayback {
                clip_id: self.clip_id(node.clip_index),
                clip_index: node.clip_index,
                cursor: node.cursor,
            }),
            query: latest.map(|query| self.query(query)),
            pose: pose_frame(&self.skeleton, &pose_output.local_transforms)
                .map(|pose| RetargetPosePreview::from_frames(self.rest.clone(), pose))
                .map_err(|error| error.to_string()),
        }
    }

    /// The one node a motion database plays through, with the search being tried.
    fn graph(&self, settings: &MotionSearchSettings) -> AnimationGraph3D {
        const VELOCITY: u16 = 0;
        const FACING: u16 = 1;
        let world = |[x, z]: [f32; 2]| Vec3::new(x, 0.0, z);
        let mut parameter_layout = ParameterLayout::default();
        *acacia_animation_core::engine::parameter_layout_vec3_names_mut(&mut parameter_layout) = HashMap::from([
            ("desiredVelocity".to_owned(), VELOCITY),
            ("desiredFacing".to_owned(), FACING),
        ]);
        *acacia_animation_core::engine::parameter_layout_vec3_defaults_mut(&mut parameter_layout) =
            vec![world(settings.desired_velocity), world(settings.desired_facing)];
        acacia_animation3d::engine::graph_new(
            self.skeleton_id,
            vec![
                GraphNode::MotionMatch {
                    db_id: self.database_id,
                    config: MotionMatchConfig {
                        pose_weight: settings.pose_weight,
                        trajectory_weight: settings.trajectory_weight,
                        query_rate: settings.query_rate,
                        inertialize_duration: settings.inertialize_duration,
                        change_threshold: settings.change_threshold,
                        async_queries: false,
                        desired_velocity_param: Some(VELOCITY),
                        desired_facing_param: Some(FACING),
                        steering_half_life: settings.steering_half_life,
                    },
                    state_offset: 0,
                    out: 0,
                },
                GraphNode::Output { input: 0 },
            ],
            parameter_layout,
            self.clips.clone(),
            1,
            MOTION_MATCH_STATE_BYTES,
            Vec::new(),
        )
    }

    fn clip_id(&self, index: u16) -> AssetId {
        self.clips.get(usize::from(index)).copied().unwrap_or(AssetId::NIL)
    }

    fn query(&self, query: MotionQueryDebug) -> MotionDatabaseQuery {
        MotionDatabaseQuery {
            candidates: query
                .candidates
                .iter()
                .map(|candidate| MotionDatabaseCandidate {
                    frame: candidate.frame,
                    clip_id: self.clip_id(candidate.clip_index),
                    clip_index: candidate.clip_index,
                    time: candidate.time,
                    cost: candidate.cost,
                    group_costs: candidate.group_costs,
                })
                .collect(),
            accepted: query.accepted,
            seconds_since_query: query.seconds_since_query,
        }
    }
}
