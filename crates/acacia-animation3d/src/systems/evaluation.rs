/// Default number of pose arena slots when the graph does not specify one.
const DEFAULT_ARENA_SLOTS: u8 = 8;

#[derive(Clone, Copy)]
pub struct AnimationEvalOptions<'a> {
    pub dt: f32,
    pub asset_server: Option<&'a AssetServer>,
}

pub struct AnimationEvalTargets<'a> {
    pub pose_output: &'a mut PoseOutput,
    pub skinning: &'a mut SkinningData,
    pub root_motion: Option<&'a mut RootMotionDelta>,
    pub morph_weights: Option<&'a mut MorphWeights>,
}

struct AnimationRuntimeInputs<'a, 'w> {
    skeleton_id: AssetId,
    physics_world: Option<&'a PhysicsWorld3D>,
    entity_global: Option<Mat4>,
    tag_events: Option<&'a mut EventWriter<'w, AnimationTagEvent>>,
    motion_match_lod_level: u8,
    motion_match_lod_config: Option<&'a MotionMatchLodConfig>,
    motion_match_async_queries: Option<&'a MotionMatchAsyncQueries>,
    scratch: &'a mut AnimationEntityEvaluationScratch,
}

type AnimationEvaluateItem<'a> = (
    Entity,
    &'a mut SkeletonRef,
    &'a mut Animator3D,
    &'a mut PoseOutput,
    &'a mut SkinningData,
    Option<&'a mut MorphWeights>,
    Option<&'a GlobalTransform3D>,
    Option<&'a mut RootMotionDelta>,
    Option<&'a crate::ragdoll::RagdollMapping>,
);

type AnimationControllerItem<'a> = (
    Entity,
    &'a SkeletonRef,
    &'a Animator3D,
    &'a PoseOutput,
    Option<&'a MorphWeights>,
    Option<&'a SkinningData>,
);
type MorphAnimationConsumerItem<'a> = (Entity, &'a mut MorphWeights, &'a MorphTargetRef);
type SkinningAnimationConsumerItem<'a> = (Entity, &'a mut SkinningData, &'a SkinRef);
type AnimationParentItem<'a> = (Entity, &'a Parent);
type AnimationTargetLookupItem<'a> = (Entity, &'a TransformAnimationTarget3D);
type AnimationLocalTransformLookupItem<'a> = (Entity, &'a LocalTransform3D);
type TransformAnimationTargetApplyItem<'a> = (
    Entity,
    &'a TransformAnimationTarget3D,
    &'a mut LocalTransform3D,
);

#[derive(Default)]
pub struct AnimationControllerOutputCache {
    controllers: HashMap<Entity, AnimationControllerSnapshot>,
    seen_controllers: HashSet<Entity>,
    controller_import_scales: Vec<(Entity, f32)>,
    controller_boundaries: HashSet<Entity>,
    unready_controller_boundaries: HashSet<Entity>,
    parents: HashMap<Entity, Entity>,
    targets: HashMap<Entity, TransformAnimationTarget3D>,
    local_transforms: HashMap<Entity, LocalTransform3D>,
}

impl acacia_core::Resource for AnimationControllerOutputCache {}

#[cfg(feature = "runtime-render")]
#[derive(Default)]
pub struct SkinnedMorphSyncCache {
    entries: HashMap<Entity, SkinnedMorphSyncState>,
    seen: HashSet<Entity>,
}

#[cfg(feature = "runtime-render")]
impl acacia_core::Resource for SkinnedMorphSyncCache {}

#[cfg(feature = "runtime-render")]
struct SkinnedMorphSyncState {
    morph_identity: usize,
    weights: Vec<(String, f32)>,
    scripted_weights: Vec<(String, f32)>,
    output_revision: u64,
}

#[derive(Default)]
pub struct AnimationGraphSkeletonMismatchReports {
    reported: HashSet<(AssetId, AssetId)>,
}

impl AnimationGraphSkeletonMismatchReports {
    pub fn should_report(&mut self, graph_id: AssetId, skeleton_id: AssetId) -> bool {
        self.reported.insert((graph_id, skeleton_id))
    }
}

impl acacia_core::Resource for AnimationGraphSkeletonMismatchReports {}

struct AnimationEntityEvaluationScratch {
    binding: Option<Arc<Result<AnimationPoseBinding, crate::skeleton::BoneLodError>>>,
    lod_binding_key: Option<(usize, usize, u8)>,
    expanded_pose: Vec<BoneTransform>,
    clip_sampling: crate::clip_source::ClipSamplingScratch,
    reported_sampling_errors: HashSet<String>,
    arena: PoseArena,
    model_space: Vec<Mat4>,
    active_montages: HashMap<String, ActiveMontageSample>,
    finished_montage_slots: Vec<String>,
    sampled_assets: Vec<(Arc<AnimationClip3D>, f32, f32)>,
    combined_morph_weights: HashMap<String, f32>,
    last_seen_frame: u64,
    graph_identity: usize,
    skeleton_identity: usize,
    parameter_revision: u64,
    restore_revision: u64,
    speed_bits: u32,
    lod_level: u8,
    has_evaluated: bool,
    settled: bool,
    graph_is_continuous: bool,
    pose_history: AnimationPoseHistory,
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
            finished_montage_slots: Vec::new(),
            sampled_assets: Vec::new(),
            combined_morph_weights: HashMap::new(),
            last_seen_frame: 0,
            graph_identity: 0,
            skeleton_identity: 0,
            parameter_revision: 0,
            restore_revision: 0,
            speed_bits: 0,
            lod_level: 0,
            has_evaluated: false,
            settled: false,
            graph_is_continuous: false,
            pose_history: AnimationPoseHistory::default(),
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
                | crate::graph::node::GraphNode::StateMachine { .. }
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

    fn finish_frame(&mut self, frame: u64) {
        self.entries
            .retain(|_, scratch| scratch.last_seen_frame == frame);
    }
}

impl acacia_core::Resource for AnimationEvaluationCache {}

type RootMotionApplyItem<'a> = (
    Entity,
    &'a Animator3D,
    &'a mut RootMotionDelta,
    Option<&'a mut LocalTransform3D>,
    Option<&'a mut GlobalTransform3D>,
    Option<&'a crate::ragdoll::RagdollControl>,
);

type SocketSourceItem<'a> = (Entity, &'a SkeletonRef, &'a PoseOutput);
#[cfg(feature = "runtime-render")]
type SkinnedMeshSyncItem<'a> = (
    Entity,
    &'a mut SkinRef,
    &'a SkinningData,
    &'a mut SkinnedMeshRenderer3D,
);
#[cfg(feature = "runtime-render")]
type MorphTargetSyncItem<'a> = (
    Entity,
    &'a mut MorphTargetRef,
    &'a MorphWeights,
    Option<&'a ScriptedMorphWeights>,
    &'a mut MeshFilter3D,
    Option<&'a mut SkinnedMeshRenderer3D>,
);
type SocketTransformItem<'a> = (
    Entity,
    Option<&'a LocalTransform3D>,
    Option<&'a GlobalTransform3D>,
    Option<&'a Parent>,
    Option<&'a SocketAttachment>,
);
type SocketUpdateItem<'a> = (Entity, &'a SocketAttachment, &'a mut GlobalTransform3D);
type TransformPropagateItem<'a> = (
    Entity,
    Option<&'a LocalTransform3D>,
    Option<&'a mut GlobalTransform3D>,
    Option<&'a Parent>,
    Option<&'a SocketAttachment>,
);

#[derive(Clone, Copy)]
struct TransformSnapshot {
    local: Option<LocalTransform3D>,
    global: Option<GlobalTransform3D>,
    parent: Option<Entity>,
    global_override: bool,
}

#[derive(Clone)]
struct SocketSourceSnapshot {
    skeleton: Arc<Skeleton>,
    pose: Vec<BoneTransform>,
}

#[derive(Clone)]
struct SocketSourceTransformSnapshot {
    local: Option<LocalTransform3D>,
    global: Option<GlobalTransform3D>,
    parent: Option<Entity>,
    socket: Option<SocketAttachment>,
}

#[derive(Clone)]
struct AnimationControllerSnapshot {
    pose: Vec<BoneTransform>,
    morph_weights: Option<MorphWeights>,
    skinning_matrices: Option<Vec<Mat4>>,
    import_scale: f32,
    model_space: Vec<Mat4>,
}

// ---------------------------------------------------------------------------
// evaluate_single_entity
// ---------------------------------------------------------------------------

/// Evaluate animation for a single entity.
///
/// This is the core per-entity logic extracted so that it can be called from the
/// ECS system and from unit tests without requiring a full `World`.
///
/// Steps:
/// 1. Create (or reset) a [`PoseArena`] sized for the graph.
/// 2. Build an [`EvalContext`] for the entity.
/// 3. Evaluate the compiled animation graph.
/// 4. Copy the output pose into [`PoseOutput`].
/// 5. Compute skinning matrices and write to [`SkinningData`].
/// 6. Reset trigger parameters so they only fire for one frame.
pub fn evaluate_single_entity(
    skeleton: &Skeleton,
    graph: &AnimationGraph,
    animator: &mut Animator3D,
    pose_output: &mut PoseOutput,
    skinning: &mut SkinningData,
    options: AnimationEvalOptions<'_>,
    entity: Entity,
) {
    evaluate_single_entity_with_outputs(
        skeleton,
        graph,
        animator,
        AnimationEvalTargets {
            pose_output,
            skinning,
            root_motion: None,
            morph_weights: None,
        },
        options,
        entity,
    );
}

pub fn evaluate_single_entity_with_outputs(
    skeleton: &Skeleton,
    graph: &AnimationGraph,
    animator: &mut Animator3D,
    targets: AnimationEvalTargets<'_>,
    options: AnimationEvalOptions<'_>,
    entity: Entity,
) {
    let mut scratch = AnimationEntityEvaluationScratch::default();
    evaluate_single_entity_with_runtime(
        skeleton,
        graph,
        animator,
        targets,
        options,
        entity,
        AnimationRuntimeInputs {
            skeleton_id: graph.skeleton_id,
            physics_world: None,
            entity_global: None,
            tag_events: None,
            motion_match_lod_level: 0,
            motion_match_lod_config: None,
            motion_match_async_queries: None,
            scratch: &mut scratch,
        },
    );
}

fn evaluate_single_entity_with_runtime(
    skeleton: &Skeleton,
    graph: &AnimationGraph,
    animator: &mut Animator3D,
    targets: AnimationEvalTargets<'_>,
    options: AnimationEvalOptions<'_>,
    entity: Entity,
    runtime: AnimationRuntimeInputs<'_, '_>,
) {
    let AnimationRuntimeInputs {
        skeleton_id,
        physics_world,
        entity_global,
        tag_events,
        motion_match_lod_level,
        motion_match_lod_config,
        motion_match_async_queries,
        scratch,
    } = runtime;
    let lod = match scratch.prepare_lod(skeleton, graph, animator) {
        Ok(lod) => lod,
        Err(error) => {
            let message = error.to_string();
            if scratch.reported_sampling_errors.insert(message.clone()) {
                tracing::error!(?entity, "animation bone LOD failed: {message}");
            }
            write_rest_pose(skeleton, targets.pose_output, targets.skinning, scratch);
            if let Some(weights) = targets.morph_weights {
                weights.weights.clear();
            }
            if let Some(delta) = targets.root_motion {
                *delta = RootMotionDelta::default();
            }
            return;
        }
    };
    let evaluation_skeleton = lod.as_ref().map_or(skeleton, |lod| lod.skeleton());
    let bone_count = evaluation_skeleton.bone_count;
    let max_slots = if graph.max_concurrent_poses > 0 {
        graph.max_concurrent_poses
    } else {
        DEFAULT_ARENA_SLOTS
    };

    scratch
        .arena
        .ensure_capacity_and_reset(max_slots, bone_count);

    let effective_dt = options.dt * animator.speed;
    collect_active_montage_samples(
        animator,
        options.asset_server,
        effective_dt,
        &mut scratch.active_montages,
        &mut scratch.finished_montage_slots,
    );

    let ctx = EvalContext {
        sampling: crate::clip_source::ClipSamplingContext::new(
            skeleton_id,
            std::mem::take(&mut scratch.clip_sampling),
        )
        .with_lod(lod.clone()),
        delta_time: effective_dt,
        skeleton: evaluation_skeleton,
        asset_server: options.asset_server,
        physics_world,
        entity_global,
        active_montages: Some(&scratch.active_montages),
        motion_match_lod_config,
        motion_match_lod_level,
        motion_match_async_queries,
        entity,
    };

    // Evaluate the graph. The output slot index tells us where the final pose
    // landed in the arena.
    let eval_result = evaluate_detailed_with_instance(
        &graph.nodes,
        &mut animator.graph_instance,
        &animator.parameters,
        &mut scratch.arena,
        &ctx,
    );

    scratch.clip_sampling = ctx.sampling.into_scratch();
    let mut current_errors = HashSet::new();
    for diagnostic in &eval_result.diagnostics {
        if matches!(diagnostic.error, crate::ClipSampleError::Unavailable { .. }) {
            continue;
        }
        let message = format!(
            "clip {} (retarget {:?}): {}",
            diagnostic.clip.clip_id, diagnostic.clip.retarget_map, diagnostic.error
        );
        if !scratch.reported_sampling_errors.contains(&message) {
            tracing::error!(?entity, graph = %animator.graph_instance.graph_id(), "animation sampling failed: {message}");
        }
        current_errors.insert(message);
    }
    scratch.reported_sampling_errors = current_errors;

    emit_sampled_clip_tag_events(
        animator,
        entity,
        &eval_result.sampled_clips,
        options.asset_server,
        tag_events,
        &mut scratch.sampled_assets,
    );
    apply_sampled_clip_morph_tracks(
        targets.morph_weights,
        &eval_result.sampled_clips,
        options.asset_server,
        &mut scratch.combined_morph_weights,
        &mut scratch.clip_sampling.streams,
    );

    if let Some(root_motion) = targets.root_motion {
        *root_motion = eval_result.root_motion;
    }

    // Copy the output pose to PoseOutput.
    let pose_changed = if let Some(slot_idx) = eval_result.output_slot {
        let result = scratch.arena.slot(slot_idx);
        let result = if let Some(lod) = &lod {
            lod.expand(&result.transforms, &mut scratch.expanded_pose);
            &scratch.expanded_pose
        } else {
            &result.transforms
        };
        let changed = targets.pose_output.local_transforms != *result;
        targets.pose_output.local_transforms.clone_from(result);
        changed
    } else {
        // No output node in the graph -- fall back to the skeleton rest pose.
        let len = targets
            .pose_output
            .local_transforms
            .len()
            .min(skeleton.rest_pose.len());
        let changed = targets.pose_output.local_transforms[..len] != skeleton.rest_pose[..len];
        targets.pose_output.local_transforms[..len].copy_from_slice(&skeleton.rest_pose[..len]);
        changed
    };

    // Compute skinning matrices from the resulting local-space poses.
    if pose_changed
        || !scratch.has_evaluated
        || targets.skinning.matrices.len() != skeleton.bone_count as usize
    {
        if let (Some(lod), Some(slot)) = (&lod, eval_result.output_slot) {
            lod.skinning_matrices_into(
                &scratch.arena.slot(slot).transforms,
                &mut scratch.model_space,
                &mut targets.skinning.matrices,
            );
        } else {
            compute_skinning_matrices_into(
                skeleton,
                &targets.pose_output.local_transforms,
                &mut scratch.model_space,
                &mut targets.skinning.matrices,
            );
        }
    }

    // Reset triggers so they only fire for one evaluation frame.
    animator.parameters.reset_triggers();
    scratch.finish_evaluation(skeleton, graph, animator, pose_changed);
}

fn write_rest_pose(
    skeleton: &Skeleton,
    pose_output: &mut PoseOutput,
    skinning: &mut SkinningData,
    scratch: &mut AnimationEntityEvaluationScratch,
) -> bool {
    let len = pose_output
        .local_transforms
        .len()
        .min(skeleton.rest_pose.len());
    let pose_changed = pose_output.local_transforms[..len] != skeleton.rest_pose[..len];
    if pose_changed {
        pose_output.local_transforms[..len].copy_from_slice(&skeleton.rest_pose[..len]);
    }
    if pose_changed || skinning.matrices.len() != skeleton.bone_count as usize {
        compute_skinning_matrices_into(
            skeleton,
            &pose_output.local_transforms,
            &mut scratch.model_space,
            &mut skinning.matrices,
        );
    }
    pose_changed
}

fn clear_root_motion(root_motion: &mut Option<&mut RootMotionDelta>) {
    if let Some(delta) = root_motion {
        **delta = RootMotionDelta::default();
    }
}

fn resolve_graph_asset(
    server: &AssetServer,
    animator: &mut Animator3D,
) -> Option<Arc<AnimationGraph>> {
    let graph_id = animator.graph_instance.graph_id();
    if graph_id == AssetId::NIL {
        return None;
    }

    if let Some(graph) = animator.graph_instance.graph.get() {
        animator.sync_to_graph(&graph);
        return Some(graph);
    }

    match server.get_handle::<AnimationGraph>(graph_id) { Some(handle) => {
        animator.set_graph_handle(handle);
    } _ => if animator.graph_instance.graph.state() == HandleState::NotLoaded
        && server.has_catalog_entry(graph_id)
    {
        animator.set_graph_handle(server.load::<AnimationGraph>(graph_id));
    }}

    let graph = animator.graph_instance.graph.get()?;
    animator.sync_to_graph(&graph);
    Some(graph)
}
