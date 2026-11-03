//! Runtime inspection of an animator: what its latest evaluation read, ran
//! and sampled.

use acacia_core::AssetId;
use acacia_ecs::Component;
use serde::{Deserialize, Serialize};

use crate::graph::eval::SampledClipRange;
use crate::graph::node::MotionMatchConfig;
use crate::graph::parameter::AnimationParameters;
use crate::motion_matching::database::{MotionDatabase, TagMask};
use crate::motion_matching::query::{MotionMatchResult, rank_database};

/// Records a snapshot of each evaluation of the animator on the same entity.
///
/// Runtime only: it is not saved in scenes or in the animator's state, and an
/// animator without it records nothing. It never changes whether, when or how
/// the animator evaluates, so a settled animator, which is not evaluated,
/// keeps the snapshot of its latest evaluation.
#[derive(Debug, Clone, Component)]
pub struct AnimatorDebug3D {
    /// The most motion match candidates a query record keeps.
    pub candidate_count: usize,
    snapshot: Option<AnimatorDebugSnapshot>,
    /// The previous evaluation's motion match entries while one is recorded.
    previous_motion_matches: Vec<MotionMatchDebug>,
    ranked: Vec<MotionMatchResult>,
}

impl Default for AnimatorDebug3D {
    fn default() -> Self {
        Self {
            candidate_count: 8,
            snapshot: None,
            previous_motion_matches: Vec::new(),
            ranked: Vec::new(),
        }
    }
}

/// What one evaluation of an animator read, ran and sampled.
///
/// Node, state and transition indices refer to `graph`, and parameter indices
/// to the animator's parameter layout.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AnimatorDebugSnapshot {
    /// The animator's graph asset.
    pub graph: AssetId,
    /// One entry per state machine that ran, in node index order. A nested
    /// machine has one only while its state runs.
    pub state_machines: Vec<StateMachineDebug>,
    /// The parameter values the evaluation read, before its triggers reset.
    pub parameters: AnimationParameters,
    /// The clips the output pose sampled.
    pub clips: Vec<SampledClipRange>,
    /// One entry per motion match node that ran, in node index order.
    pub motion_matches: Vec<MotionMatchDebug>,
}

/// A state machine after an evaluation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct StateMachineDebug {
    /// The machine's node index.
    pub node: u16,
    /// The current state, or while a transition runs the state it leaves.
    pub state: u16,
    /// The normalized time of `state`: the cursor of the highest-weight clip
    /// its pose sampled (the first on a tie) over that clip's duration, so the
    /// integer part counts passes; a clip that plays once stays in 0..=1.
    /// `None` when the state sampled no clip, the clip has no duration, or a
    /// frozen pose stands in for the state.
    pub normalized_time: Option<f32>,
    /// The running transition. A transition that completed in this
    /// evaluation left the machine settled on its target.
    pub transition: Option<TransitionDebug>,
}

/// A running state machine transition.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TransitionDebug {
    /// Index into the machine's transitions, or
    /// [`crate::graph::node::STATE_MACHINE_PLAYED_TRANSITION`] for a fade a play
    /// started.
    pub index: u16,
    /// The state the transition enters.
    pub target: u16,
    /// The normalized time of `target`, as
    /// [`StateMachineDebug::normalized_time`].
    pub target_normalized_time: Option<f32>,
    /// Elapsed over duration after this evaluation's advance, in 0..=1.
    pub progress: f32,
    /// A pose frozen when the transition began stands in for the state it
    /// leaves.
    pub frozen: bool,
}

/// A motion match node after an evaluation.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MotionMatchDebug {
    /// The node's index.
    pub node: u16,
    /// The motion database the node queries.
    pub database: AssetId,
    /// The selected clip the node stored: the result it accepted, if any.
    pub clip_index: u16,
    /// The cursor the node stored: advanced by this evaluation, or not when
    /// the clip failed to sample.
    pub cursor: f32,
    /// The latest query boundary that consumed a result. It stays until the
    /// next one, and is dropped when the node stops running, on a restore and
    /// on a graph change.
    pub query: Option<MotionQueryDebug>,
}

/// A query boundary that consumed a result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MotionQueryDebug {
    /// The query the result was computed on: the consuming evaluation's for a
    /// synchronous query, and for an asynchronous one the query its request
    /// carried, encoded one query period before.
    pub features: Vec<f32>,
    /// The frames ranked on `features`, lowest cost first, at most
    /// [`AnimatorDebug3D::candidate_count`]. The first is the result.
    pub candidates: Vec<MotionCandidateDebug>,
    /// The node switched to the result.
    pub accepted: bool,
    /// The evaluation time since the result was consumed: 0 on that
    /// evaluation, then each later evaluation's delta time added.
    pub seconds_since_query: f32,
}

/// A database frame ranked for a query.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct MotionCandidateDebug {
    /// The database frame.
    pub frame: usize,
    /// The frame's clip, an index into the database's clips.
    pub clip_index: u16,
    /// The frame's time in its clip, in seconds.
    pub time: f32,
    /// The frame's cost against the query's features.
    pub cost: f32,
    /// `cost` by feature group: pose positions, pose velocities, trajectory
    /// positions and trajectory facings. Summed in order they are `cost`.
    pub group_costs: [f32; 4],
}

/// A result a motion match node consumed at a query boundary.
pub(crate) struct ConsumedQuery<'a> {
    pub(crate) database: &'a MotionDatabase,
    pub(crate) features: &'a [f32],
    pub(crate) tag_mask: TagMask,
    pub(crate) config: &'a MotionMatchConfig,
    pub(crate) accepted: bool,
}

impl AnimatorDebug3D {
    /// The snapshot of the latest evaluation. `None` until the animator first
    /// updates with this component.
    pub fn snapshot(&self) -> Option<&AnimatorDebugSnapshot> {
        self.snapshot.as_ref()
    }

    /// What an evaluation of a settled animator would record: a settled graph
    /// runs no node that records or samples a clip.
    pub(crate) fn record_settled(&mut self, graph: AssetId, parameters: &AnimationParameters) {
        self.snapshot
            .get_or_insert_with(|| AnimatorDebugSnapshot::new(graph, parameters));
    }

    /// Drops the motion match records, which a restore or another graph
    /// leaves stale.
    pub(crate) fn forget_motion_matches(&mut self) {
        if let Some(snapshot) = &mut self.snapshot {
            snapshot.motion_matches.clear();
        }
    }

    pub(crate) fn begin_graph(&mut self, graph: AssetId, parameters: &AnimationParameters) {
        let snapshot = self
            .snapshot
            .get_or_insert_with(|| AnimatorDebugSnapshot::new(graph, parameters));
        snapshot.state_machines.clear();
        std::mem::swap(
            &mut snapshot.motion_matches,
            &mut self.previous_motion_matches,
        );
        snapshot.motion_matches.clear();
    }

    pub(crate) fn finish_graph(&mut self) {
        self.previous_motion_matches.clear();
    }

    /// A later run of the same machine in one evaluation replaces its entry.
    pub(crate) fn record_state_machine(&mut self, entry: StateMachineDebug) {
        if let Some(snapshot) = &mut self.snapshot {
            let found = snapshot
                .state_machines
                .binary_search_by_key(&entry.node, |machine| machine.node);
            match found {
                Ok(at) => snapshot.state_machines[at] = entry,
                Err(at) => snapshot.state_machines.insert(at, entry),
            }
        }
    }

    /// Records a node that stored its selection. Without a consumed result it
    /// keeps the node's latest record: one from an earlier run in this
    /// evaluation as it is, one from the previous evaluation `delta_time`
    /// older.
    pub(crate) fn record_motion_match(
        &mut self,
        mut entry: MotionMatchDebug,
        consumed: Option<ConsumedQuery<'_>>,
        delta_time: f32,
    ) {
        let Some(snapshot) = &mut self.snapshot else {
            return;
        };
        let found = snapshot
            .motion_matches
            .binary_search_by_key(&entry.node, |node| node.node);
        entry.query = if let Some(consumed) = consumed {
            Some(consumed.record(self.candidate_count, &mut self.ranked))
        } else if let Ok(at) = found {
            snapshot.motion_matches[at].query.take()
        } else {
            self.previous_motion_matches
                .iter_mut()
                .find(|node| node.node == entry.node && node.database == entry.database)
                .and_then(|node| node.query.take())
                .map(|mut query| {
                    query.seconds_since_query += delta_time;
                    query
                })
        };
        match found {
            Ok(at) => snapshot.motion_matches[at] = entry,
            Err(at) => snapshot.motion_matches.insert(at, entry),
        }
    }

    /// Records what the animator's evaluation read and its output sampled.
    pub(crate) fn record_evaluation(
        &mut self,
        graph: AssetId,
        parameters: &AnimationParameters,
        clips: &[SampledClipRange],
    ) {
        let snapshot = self
            .snapshot
            .get_or_insert_with(|| AnimatorDebugSnapshot::new(graph, parameters));
        snapshot.graph = graph;
        snapshot.parameters.clone_from(parameters);
        snapshot.clips.clear();
        snapshot.clips.extend_from_slice(clips);
    }
}

impl AnimatorDebugSnapshot {
    fn new(graph: AssetId, parameters: &AnimationParameters) -> Self {
        Self {
            graph,
            state_machines: Vec::new(),
            parameters: parameters.clone(),
            clips: Vec::new(),
            motion_matches: Vec::new(),
        }
    }
}

impl ConsumedQuery<'_> {
    fn record(&self, limit: usize, ranked: &mut Vec<MotionMatchResult>) -> MotionQueryDebug {
        rank_database(
            self.database,
            self.features,
            self.tag_mask,
            self.config,
            limit,
            ranked,
        );
        let candidates = ranked
            .iter()
            .map(|result| MotionCandidateDebug {
                frame: result.frame,
                clip_index: result.clip_index,
                time: result.time,
                cost: result.cost,
                group_costs: self
                    .database
                    .frame(result.frame)
                    .and_then(|frame| {
                        self.database
                            .schema
                            .group_costs(self.features, frame, self.config)
                    })
                    .unwrap_or_default(),
            })
            .collect();
        MotionQueryDebug {
            features: self.features.to_vec(),
            candidates,
            accepted: self.accepted,
            seconds_since_query: 0.0,
        }
    }
}
