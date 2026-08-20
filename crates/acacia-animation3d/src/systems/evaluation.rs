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
    physics_world: Option<&'a PhysicsWorld3D>,
    entity_global: Option<Mat4>,
    tag_events: Option<&'a mut EventWriter<'w, AnimationTagEvent>>,
    motion_match_lod_level: u8,
    motion_match_lod_config: Option<&'a MotionMatchLodConfig>,
    motion_match_async_queries: Option<&'a MotionMatchAsyncQueries>,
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
    controller_boundaries: HashSet<Entity>,
    unready_controller_boundaries: HashSet<Entity>,
    parents: HashMap<Entity, Entity>,
    targets: HashMap<Entity, TransformAnimationTarget3D>,
    local_transforms: HashMap<Entity, LocalTransform3D>,
}

impl acacia_core::Resource for AnimationControllerOutputCache {}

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

type RootMotionApplyItem<'a> = (
    Entity,
    &'a Animator3D,
    &'a RootMotionDelta,
    Option<&'a mut LocalTransform3D>,
    Option<&'a mut GlobalTransform3D>,
);

type SocketSourceItem<'a> = (Entity, &'a SkeletonRef, &'a PoseOutput);
type SkinnedMeshSyncItem<'a> = (
    &'a mut SkinRef,
    &'a SkinningData,
    &'a mut SkinnedMeshRenderer3D,
);
type MorphTargetSyncItem<'a> = (
    Entity,
    &'a mut MorphTargetRef,
    &'a MorphWeights,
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
    morph_weights: Option<Vec<(String, f32)>>,
    skinning_matrices: Option<Vec<Mat4>>,
    import_scale: f32,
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
    evaluate_single_entity_with_runtime(
        skeleton,
        graph,
        animator,
        targets,
        options,
        entity,
        AnimationRuntimeInputs {
            physics_world: None,
            entity_global: None,
            tag_events: None,
            motion_match_lod_level: 0,
            motion_match_lod_config: None,
            motion_match_async_queries: None,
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
        physics_world,
        entity_global,
        tag_events,
        motion_match_lod_level,
        motion_match_lod_config,
        motion_match_async_queries,
    } = runtime;
    let bone_count = skeleton.bone_count;
    let max_slots = if graph.max_concurrent_poses > 0 {
        graph.max_concurrent_poses
    } else {
        DEFAULT_ARENA_SLOTS
    };

    // Allocate a per-evaluation pose arena.
    let mut arena = PoseArena::new(max_slots, bone_count);

    let effective_dt = options.dt * animator.speed;
    let active_montages =
        collect_active_montage_samples(animator, options.asset_server, effective_dt);

    let ctx = EvalContext {
        delta_time: effective_dt,
        skeleton,
        asset_server: options.asset_server,
        physics_world,
        entity_global,
        active_montages: Some(&active_montages),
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
        &mut arena,
        &ctx,
    );

    emit_sampled_clip_tag_events(
        animator,
        entity,
        &eval_result.sampled_clips,
        options.asset_server,
        tag_events,
    );
    apply_sampled_clip_morph_tracks(
        targets.morph_weights,
        &eval_result.sampled_clips,
        options.asset_server,
    );

    if let Some(root_motion) = targets.root_motion {
        *root_motion = eval_result.root_motion;
    }

    // Copy the output pose to PoseOutput.
    if let Some(slot_idx) = eval_result.output_slot {
        let result = arena.slot(slot_idx);
        let len = targets
            .pose_output
            .local_transforms
            .len()
            .min(result.transforms.len());
        targets.pose_output.local_transforms[..len].copy_from_slice(&result.transforms[..len]);
    } else {
        // No output node in the graph -- fall back to the skeleton rest pose.
        let len = targets
            .pose_output
            .local_transforms
            .len()
            .min(skeleton.rest_pose.len());
        targets.pose_output.local_transforms[..len].copy_from_slice(&skeleton.rest_pose[..len]);
    }

    // Compute skinning matrices from the resulting local-space poses.
    targets.skinning.matrices =
        compute_skinning_matrices(skeleton, &targets.pose_output.local_transforms);

    // Reset triggers so they only fire for one evaluation frame.
    animator.parameters.reset_triggers();
}

fn write_rest_pose(skeleton: &Skeleton, pose_output: &mut PoseOutput, skinning: &mut SkinningData) {
    let len = pose_output
        .local_transforms
        .len()
        .min(skeleton.rest_pose.len());
    pose_output.local_transforms[..len].copy_from_slice(&skeleton.rest_pose[..len]);
    skinning.matrices = compute_skinning_matrices(skeleton, &pose_output.local_transforms);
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

    if let Some(handle) = server.get_handle::<AnimationGraph>(graph_id) {
        animator.set_graph_handle(handle);
    } else if animator.graph_instance.graph.state() == HandleState::NotLoaded
        && server.has_catalog_entry(graph_id)
    {
        animator.set_graph_handle(server.load::<AnimationGraph>(graph_id));
    }

    let graph = animator.graph_instance.graph.get()?;
    animator.sync_to_graph(&graph);
    Some(graph)
}

fn collect_active_montage_samples(
    animator: &mut Animator3D,
    asset_server: Option<&AssetServer>,
    dt: f32,
) -> HashMap<String, ActiveMontageSample> {
    let mut samples = HashMap::new();
    let Some(server) = asset_server else {
        return samples;
    };
    let mut finished_slots = Vec::new();

    for (slot, instance) in animator.montage_instances_mut() {
        let Some(montage) = resolve_montage_asset(server, instance.montage_id) else {
            continue;
        };
        let previous_section = instance.current_section;
        let previous_cursor = instance.cursor;
        instance.tick(dt, &montage);
        if instance.is_finished() {
            finished_slots.push(slot.clone());
            continue;
        }
        let Some(section) = montage.sections.get(instance.current_section as usize) else {
            finished_slots.push(slot.clone());
            continue;
        };
        samples.insert(
            slot.clone(),
            ActiveMontageSample {
                clip_id: section.clip_id,
                previous_cursor: if previous_section == instance.current_section {
                    previous_cursor
                } else {
                    section.clip_start
                },
                cursor: instance.cursor,
                weight: instance.blend_weight,
                root_motion: montage.root_motion,
            },
        );
    }

    for slot in finished_slots {
        animator.montage_instances_mut().remove(&slot);
    }

    samples
}

fn resolve_montage_asset(server: &AssetServer, montage_id: AssetId) -> Option<Arc<Montage>> {
    if montage_id == AssetId::NIL {
        return None;
    }
    if let Some(handle) = server.get_handle::<Montage>(montage_id) {
        return handle.get();
    }
    if server.has_catalog_entry(montage_id) {
        return server.load::<Montage>(montage_id).get();
    }
    None
}

fn resolve_animation_clip_asset(
    server: &AssetServer,
    clip_id: AssetId,
) -> Option<Arc<AnimationClip3D>> {
    if clip_id == AssetId::NIL {
        return None;
    }
    if let Some(handle) = server.get_handle::<AnimationClip3D>(clip_id) {
        return handle.get();
    }
    if server.has_catalog_entry(clip_id) {
        return server.load::<AnimationClip3D>(clip_id).get();
    }
    None
}

fn emit_sampled_clip_tag_events(
    animator: &mut Animator3D,
    entity: Entity,
    sampled_clips: &[SampledClipRange],
    asset_server: Option<&AssetServer>,
    tag_events: Option<&mut EventWriter<'_, AnimationTagEvent>>,
) {
    let Some(server) = asset_server else {
        return;
    };

    let mut sampled_assets = Vec::new();
    for range in sampled_clips {
        let Some(clip) = resolve_animation_clip_asset(server, range.clip_id) else {
            continue;
        };
        sampled_assets.push((
            clip.clone(),
            clip.wrap_time(range.cursor),
            clip.wrap_time(range.previous_cursor),
        ));
    }

    let events = animator
        .tag_tracker_mut()
        .update_many(
            sampled_assets
                .iter()
                .map(|(clip, time, prev_time)| AnimationTagSample {
                    tags: &clip.tags,
                    time: *time,
                    prev_time: *prev_time,
                }),
        );

    if let Some(writer) = tag_events {
        for (tag_name, event_type, payload) in events {
            writer.send(AnimationTagEvent {
                entity,
                tag_name,
                event_type,
                payload,
            });
        }
    }
}

fn apply_sampled_clip_morph_tracks(
    morph_weights: Option<&mut MorphWeights>,
    sampled_clips: &[SampledClipRange],
    asset_server: Option<&AssetServer>,
) {
    let Some(morph_weights) = morph_weights else {
        return;
    };
    morph_weights.weights.clear();

    let Some(server) = asset_server else {
        return;
    };

    let mut combined = BTreeMap::<String, f32>::new();
    for range in sampled_clips {
        let Some(clip) = resolve_animation_clip_asset(server, range.clip_id) else {
            continue;
        };
        if clip.morph_tracks.is_empty() {
            continue;
        }
        let time = clip.wrap_time(range.cursor);
        for track in &clip.morph_tracks {
            let weight = track.weights.sample(time) * range.weight;
            if weight.is_finite() && weight.abs() > f32::EPSILON {
                *combined.entry(track.target_name.clone()).or_default() += weight;
            }
        }
    }

    morph_weights.weights = combined
        .into_iter()
        .filter(|(_, weight)| weight.is_finite() && weight.abs() > f32::EPSILON)
        .collect();
}
