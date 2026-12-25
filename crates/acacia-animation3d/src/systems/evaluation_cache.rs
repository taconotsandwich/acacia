use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use acacia_core::Entity;
use acacia_core::playback::PlaybackResult;
use acacia_loader::AssetServer;
use glam::Mat4;

use crate::clip::AnimationClip3D;
use crate::components::Animator3D;
use crate::graph::eval::ActiveMontageSample;
use crate::graph::node::AnimationGraph3D;
use crate::pose::PoseArena;
use crate::skeleton::{BoneTransform, Skeleton3D};

use super::cadence::AnimationCadence;
use super::evaluation_samples::SampledSection;
use super::lod::{AnimationBindingCache, AnimationBindingKey, AnimationPoseBinding};
use super::presentation::AnimationPoseHistory;

pub(super) struct AnimationEntityEvaluationScratch {
    pub(super) binding: Option<Arc<Result<AnimationPoseBinding, crate::skeleton::BoneLodError>>>,
    pub(super) lod_binding_key: Option<AnimationBindingKey>,
    pub(super) expanded_pose: Vec<BoneTransform>,
    pub(super) clip_sampling: crate::clip_source::ClipSamplingScratch,
    pub(super) reported_sampling_errors: HashSet<String>,
    pub(super) arena: PoseArena,
    pub(super) model_space: Vec<Mat4>,
    pub(super) active_montages: HashMap<String, Vec<ActiveMontageSample>>,
    pub(super) ended_montages: Vec<(String, PlaybackResult)>,
    pub(super) sampled_assets: Vec<(Arc<AnimationClip3D>, f32, f32)>,
    pub(super) sampled_sections: Vec<SampledSection>,
    pub(super) combined_morph_weights: HashMap<String, f32>,
    pub(super) last_seen_frame: u64,
    pub(super) graph_identity: usize,
    pub(super) skeleton_identity: usize,
    pub(super) parameter_revision: u64,
    pub(super) restore_revision: u64,
    pub(super) playback_revision: u64,
    pub(super) speed_bits: u32,
    pub(super) lod_level: u8,
    pub(super) has_evaluated: bool,
    pub(super) settled: bool,
    pub(super) graph_is_continuous: bool,
    pub(super) pose_history: AnimationPoseHistory,
    pub(super) cadence: AnimationCadence,
}

impl Default for AnimationEntityEvaluationScratch {
    fn default() -> Self {
        Self {
            binding: None,
            lod_binding_key: None,
            expanded_pose: Vec::new(),
            clip_sampling: Default::default(),
            reported_sampling_errors: HashSet::new(),
            arena: PoseArena::new(0, 0),
            model_space: Vec::new(),
            active_montages: HashMap::new(),
            ended_montages: Vec::new(),
            sampled_assets: Vec::new(),
            sampled_sections: Vec::new(),
            combined_morph_weights: HashMap::new(),
            last_seen_frame: 0,
            graph_identity: 0,
            skeleton_identity: 0,
            parameter_revision: 0,
            restore_revision: 0,
            playback_revision: 0,
            speed_bits: 0,
            lod_level: 0,
            has_evaluated: false,
            settled: false,
            graph_is_continuous: false,
            pose_history: AnimationPoseHistory::default(),
            cadence: AnimationCadence::default(),
        }
    }
}

impl AnimationEntityEvaluationScratch {
    pub(super) fn needs_evaluation(
        &self,
        skeleton: &Skeleton3D,
        graph: &AnimationGraph3D,
        animator: &Animator3D,
    ) -> bool {
        let graph_identity = std::ptr::from_ref(graph).addr();
        let graph_is_continuous = if graph_identity == self.graph_identity {
            self.graph_is_continuous
        } else {
            graph_requires_continuous_evaluation(graph)
        };
        !self.has_evaluated
            || !self.settled
            || graph_is_continuous
            || !animator.montage_instances().is_empty()
            || !animator.outgoing_montages().is_empty()
            || animator.playback_revision != self.playback_revision
            || graph_identity != self.graph_identity
            || std::ptr::from_ref(skeleton).addr() != self.skeleton_identity
            || animator.parameters.revision() != self.parameter_revision
            || animator.restore_revision != self.restore_revision
            || animator.speed.to_bits() != self.speed_bits
            || animator.lod_level != self.lod_level
    }

    pub(super) fn finish_evaluation(
        &mut self,
        skeleton: &Skeleton3D,
        graph: &AnimationGraph3D,
        animator: &Animator3D,
        pose_changed: bool,
    ) {
        self.graph_identity = std::ptr::from_ref(graph).addr();
        self.skeleton_identity = std::ptr::from_ref(skeleton).addr();
        self.graph_is_continuous = self
            .binding
            .as_deref()
            .and_then(|binding| binding.as_ref().ok())
            .is_some_and(|binding| binding.continuous);
        self.parameter_revision = animator.parameters.revision();
        self.restore_revision = animator.restore_revision;
        self.playback_revision = animator.playback_revision;
        self.speed_bits = animator.speed.to_bits();
        self.lod_level = animator.lod_level;
        self.has_evaluated = true;
        self.settled = !pose_changed;
    }

    pub(super) fn finish_without_evaluation(
        &mut self,
        skeleton: &Skeleton3D,
        graph: Option<&AnimationGraph3D>,
        animator: &Animator3D,
        pose_changed: bool,
    ) {
        self.binding = None;
        self.lod_binding_key = None;
        self.graph_identity = graph.map_or(0, |graph| std::ptr::from_ref(graph).addr());
        self.skeleton_identity = std::ptr::from_ref(skeleton).addr();
        self.graph_is_continuous = false;
        self.parameter_revision = animator.parameters.revision();
        self.restore_revision = animator.restore_revision;
        self.playback_revision = animator.playback_revision;
        self.speed_bits = animator.speed.to_bits();
        self.lod_level = animator.lod_level;
        self.has_evaluated = true;
        self.settled = !pose_changed;
    }
}

pub(super) fn graph_requires_continuous_evaluation(graph: &AnimationGraph3D) -> bool {
    graph.nodes.iter().any(|node| {
        matches!(
            node,
            crate::graph::node::GraphNode::SampleClip { .. }
                | crate::graph::node::GraphNode::BlendSpace1D { .. }
                | crate::graph::node::GraphNode::BlendSpace2D { .. }
                | crate::graph::node::GraphNode::PlaybackChannel { .. }
                | crate::graph::node::GraphNode::MotionMatch { .. }
                | crate::graph::node::GraphNode::FootPlacement { .. }
        )
    })
}

#[derive(Default)]
pub(crate) struct AnimationEvaluationCache {
    pub(super) entries: HashMap<Entity, AnimationEntityEvaluationScratch>,
    pub(super) bindings: AnimationBindingCache,
    frame: u64,
    /// The frame clock's prefetches, then the fixed clock's.
    pub(super) prefetch: [crate::clip_source::ClipPrefetch; 2],
}

impl AnimationEvaluationCache {
    pub(super) fn begin_frame(&mut self) -> u64 {
        self.frame = self.frame.wrapping_add(1).max(1);
        self.frame
    }

    pub(super) fn get(&mut self, entity: Entity, frame: u64) -> &mut AnimationEntityEvaluationScratch {
        let scratch = self.entries.entry(entity).or_default();
        scratch.last_seen_frame = frame;
        scratch
    }

    /// Drop the scratches of the entities this pass did not yield; returns them.
    pub(super) fn finish_frame(&mut self, frame: u64) -> Vec<Entity> {
        let mut removed = Vec::new();
        self.entries.retain(|&entity, scratch| {
            let seen = scratch.last_seen_frame == frame;
            if !seen {
                removed.push(entity);
            }
            seen
        });
        removed
    }

    /// Start the current pass's prefetches for one clock. The budget left is
    /// what the other clock's latest pass did not admit.
    pub(super) fn begin_prefetch(
        &mut self,
        fixed: bool,
        budget: &crate::clip_source::ClipStreamingBudget,
    ) -> crate::clip_source::ClipPrefetch {
        let other = self.prefetch[usize::from(!fixed)].admitted();
        let mut prefetch = std::mem::take(&mut self.prefetch[usize::from(fixed)]);
        prefetch.begin(self.frame, budget, other);
        prefetch
    }

    /// Admit the pass's start segments, release the prefetches no clock's
    /// latest pass admitted, and count what remains held.
    pub(super) fn finish_prefetch(
        &mut self,
        fixed: bool,
        mut prefetch: crate::clip_source::ClipPrefetch,
        server: &AssetServer,
        stats: &mut crate::clip_source::ClipStreamingStats,
    ) {
        prefetch.finish(server);
        let other = &self.prefetch[usize::from(!fixed)];
        let live = [prefetch.pass(), other.pass()];
        for scratch in self.entries.values_mut() {
            scratch.clip_sampling.streams.release_prefetch(live);
        }
        let caches = self.entries.values().map(|scratch| &scratch.clip_sampling.streams);
        *stats = crate::clip_source::ClipStreamingStats {
            evicted_segments: stats.evicted_segments,
            ..prefetch.census(other, caches)
        };
        self.prefetch[usize::from(fixed)] = prefetch;
    }
}

impl acacia_core::Resource for AnimationEvaluationCache {}
