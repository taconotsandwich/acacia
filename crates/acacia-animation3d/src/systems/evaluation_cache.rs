struct AnimationEntityEvaluationScratch {
    binding: Option<Arc<Result<AnimationPoseBinding, crate::skeleton::BoneLodError>>>,
    lod_binding_key: Option<AnimationBindingKey>,
    expanded_pose: Vec<BoneTransform>,
    clip_sampling: crate::clip_source::ClipSamplingScratch,
    reported_sampling_errors: HashSet<String>,
    arena: PoseArena,
    model_space: Vec<Mat4>,
    active_montages: HashMap<String, Vec<ActiveMontageSample>>,
    ended_montages: Vec<(String, PlaybackResult)>,
    sampled_assets: Vec<(Arc<AnimationClip3D>, f32, f32)>,
    sampled_sections: Vec<SampledSection>,
    combined_morph_weights: HashMap<String, f32>,
    last_seen_frame: u64,
    graph_identity: usize,
    skeleton_identity: usize,
    parameter_revision: u64,
    restore_revision: u64,
    playback_revision: u64,
    speed_bits: u32,
    lod_level: u8,
    has_evaluated: bool,
    settled: bool,
    graph_is_continuous: bool,
    pose_history: AnimationPoseHistory,
    cadence: AnimationCadence,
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
    fn needs_evaluation(
        &self,
        skeleton: &Skeleton,
        graph: &AnimationGraph,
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

    fn finish_evaluation(
        &mut self,
        skeleton: &Skeleton,
        graph: &AnimationGraph,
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

    fn finish_without_evaluation(
        &mut self,
        skeleton: &Skeleton,
        graph: Option<&AnimationGraph>,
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

fn graph_requires_continuous_evaluation(graph: &AnimationGraph) -> bool {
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
pub struct AnimationEvaluationCache {
    entries: HashMap<Entity, AnimationEntityEvaluationScratch>,
    bindings: AnimationBindingCache,
    frame: u64,
    /// The frame clock's prefetches, then the fixed clock's.
    prefetch: [crate::clip_source::ClipPrefetch; 2],
}

impl AnimationEvaluationCache {
    fn begin_frame(&mut self) -> u64 {
        self.frame = self.frame.wrapping_add(1).max(1);
        self.frame
    }

    fn get(&mut self, entity: Entity, frame: u64) -> &mut AnimationEntityEvaluationScratch {
        let scratch = self.entries.entry(entity).or_default();
        scratch.last_seen_frame = frame;
        scratch
    }

    /// Drop the scratches of the entities this pass did not yield; returns them.
    fn finish_frame(&mut self, frame: u64) -> Vec<Entity> {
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
    fn begin_prefetch(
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
    fn finish_prefetch(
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
        let caches = self
            .entries
            .values()
            .map(|scratch| &scratch.clip_sampling.streams);
        *stats = crate::clip_source::ClipStreamingStats {
            evicted_segments: stats.evicted_segments,
            ..prefetch.census(other, caches)
        };
        self.prefetch[usize::from(fixed)] = prefetch;
    }
}

impl acacia_core::Resource for AnimationEvaluationCache {}
