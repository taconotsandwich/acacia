use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::Arc;

use acacia_app::Time;
use acacia_core::AssetId;
use acacia_core::Entity;
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::system::param::{EventWriter, Query, Res, ResMut};
use acacia_ecs::transform3d::{GlobalTransform3D, LocalTransform3D};
use acacia_gpu::{BufferStore, BufferUsages, GpuDevice};
use acacia_loader::{AssetServer, HandleState};
use acacia_mesh::{Mesh, VertexFormat};
use acacia_render::{
    MeshFilter, MeshVertexOverrideStore, SkinInfluence as RenderSkinInfluence, SkinnedMeshRenderer,
};
use glam::{Mat4, Vec3};

use crate::clip::AnimationClip3D;
use crate::components::{
    Animator3D, PoseOutput, SkeletonRef, SkinRef, SocketAttachment, TransformAnimationTarget3D,
};
use crate::graph::eval::{
    evaluate_detailed_with_instance, ActiveMontageSample, EvalContext, PhysicsWorld3D,
    SampledClipRange,
};
use crate::graph::node::CompiledAnimationGraph;
use crate::montage::Montage;
use crate::morph::{parse_scoped_morph_target_name, MorphTargetData, MorphTargetRef, MorphWeights};
use crate::motion_matching::async_query::MotionMatchAsyncQueries;
use crate::motion_matching::lod::MotionMatchLodConfig;
use crate::pose::PoseArena;
use crate::root_motion::{RootMotionDelta, RootMotionMode};
use crate::skeleton::{BoneTransform, Skeleton};
use crate::skinning::{compute_model_space_bone, compute_skinning_matrices, Skin, SkinningData};
use crate::socket::{SocketAttachmentCache, SocketAttachmentSource};
use crate::tags::{AnimationTagEvent, AnimationTagSample};

// ---------------------------------------------------------------------------
// Constants
// ---------------------------------------------------------------------------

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
    &'a mut SkinnedMeshRenderer,
);
type MorphTargetSyncItem<'a> = (
    Entity,
    &'a mut MorphTargetRef,
    &'a MorphWeights,
    &'a mut MeshFilter,
    Option<&'a mut SkinnedMeshRenderer>,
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
    graph: &CompiledAnimationGraph,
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
    graph: &CompiledAnimationGraph,
    animator: &mut Animator3D,
    targets: AnimationEvalTargets<'_>,
    options: AnimationEvalOptions<'_>,
    entity: Entity,
) {
    evaluate_single_entity_with_runtime(
        skeleton, graph, animator, targets, options, entity, None, None, None, 0, None, None,
    );
}

fn evaluate_single_entity_with_runtime(
    skeleton: &Skeleton,
    graph: &CompiledAnimationGraph,
    animator: &mut Animator3D,
    targets: AnimationEvalTargets<'_>,
    options: AnimationEvalOptions<'_>,
    entity: Entity,
    physics_world: Option<&PhysicsWorld3D>,
    entity_global: Option<Mat4>,
    tag_events: Option<&mut EventWriter<'_, AnimationTagEvent>>,
    motion_match_lod_level: u8,
    motion_match_lod_config: Option<&MotionMatchLodConfig>,
    motion_match_async_queries: Option<&MotionMatchAsyncQueries>,
) {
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
) -> Option<Arc<CompiledAnimationGraph>> {
    let graph_id = animator.graph_instance.graph_id();
    if graph_id == AssetId::NIL {
        return None;
    }

    if let Some(graph) = animator.graph_instance.graph.get() {
        animator.sync_to_graph(&graph);
        return Some(graph);
    }

    if let Some(handle) = server.get_handle::<CompiledAnimationGraph>(graph_id) {
        animator.set_graph_handle(handle);
    } else if animator.graph_instance.graph.state() == HandleState::NotLoaded
        && server.has_catalog_entry(graph_id)
    {
        animator.set_graph_handle(server.load::<CompiledAnimationGraph>(graph_id));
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
    mut tag_events: Option<&mut EventWriter<'_, AnimationTagEvent>>,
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

    if let Some(writer) = tag_events.as_deref_mut() {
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

// ---------------------------------------------------------------------------
// animation_evaluate system
// ---------------------------------------------------------------------------

/// Main animation evaluation system.
///
/// For each entity with [`SkeletonRef`], [`Animator3D`], [`PoseOutput`], and
/// [`SkinningData`], evaluate the animation graph and write results to
/// `PoseOutput` and `SkinningData`.
///
/// Scheduled in `Phase::PreRender` as `"AnimEvaluate"`.
pub fn animation_evaluate(
    mut query: Query<AnimationEvaluateItem<'_>>,
    time: Res<Time>,
    server: Res<AssetServer>,
    physics_world: Option<Res<PhysicsWorld3D>>,
    motion_lod: Res<MotionMatchLodConfig>,
    motion_async_queries: Res<MotionMatchAsyncQueries>,
    mut tag_events: EventWriter<AnimationTagEvent>,
) {
    let dt = time.delta_secs();
    let physics_world = physics_world.as_deref();

    for (
        entity,
        skeleton_ref,
        animator,
        pose_output,
        skinning,
        morph_weights,
        global,
        mut root_motion,
    ) in query.iter_mut()
    {
        if !animator.enabled {
            clear_root_motion(&mut root_motion);
            continue;
        }

        let skeleton_id = skeleton_ref.skeleton.id();
        if skeleton_ref.skeleton.get().is_none() && skeleton_id != AssetId::NIL {
            if let Some(handle) = server.get_handle::<Skeleton>(skeleton_id) {
                skeleton_ref.skeleton = handle;
            } else if skeleton_ref.skeleton.state() == HandleState::NotLoaded
                && server.has_catalog_entry(skeleton_id)
            {
                skeleton_ref.skeleton = server.load::<Skeleton>(skeleton_id);
            }
        }

        let Some(skeleton_arc) = skeleton_ref.skeleton.get() else {
            skinning.matrices.clear();
            if let Some(weights) = morph_weights {
                weights.weights.clear();
            }
            clear_root_motion(&mut root_motion);
            continue;
        };
        let skeleton: &Skeleton = &skeleton_arc;

        let Some(graph) = resolve_graph_asset(&server, animator) else {
            write_rest_pose(skeleton, pose_output, skinning);
            if animator.graph_instance.graph_id() != AssetId::NIL
                && matches!(
                    animator.graph_instance.graph.state(),
                    HandleState::Missing | HandleState::Failed
                )
            {
                if let Some(weights) = morph_weights {
                    weights.weights.clear();
                }
            }
            clear_root_motion(&mut root_motion);
            continue;
        };

        let lod_level = animator.lod_level;
        evaluate_single_entity_with_runtime(
            skeleton,
            &graph,
            animator,
            AnimationEvalTargets {
                pose_output,
                skinning,
                root_motion,
                morph_weights,
            },
            AnimationEvalOptions {
                dt,
                asset_server: Some(&server),
            },
            entity,
            physics_world,
            global.map(|transform| global_transform_to_mat4(*transform)),
            Some(&mut tag_events),
            lod_level,
            Some(&motion_lod),
            Some(&motion_async_queries),
        );
    }
}

pub fn collect_animation_controller_outputs(
    controllers: Query<AnimationControllerItem<'_>>,
    parents: Query<AnimationParentItem<'_>>,
    targets: Query<AnimationTargetLookupItem<'_>>,
    local_transforms: Query<AnimationLocalTransformLookupItem<'_>>,
    mut cache: ResMut<AnimationControllerOutputCache>,
) {
    cache.controllers.clear();
    cache.controller_boundaries.clear();
    cache.unready_controller_boundaries.clear();
    cache.parents.clear();
    cache.targets.clear();
    cache.local_transforms.clear();
    for (entity, parent) in parents.iter() {
        cache.parents.insert(entity, parent.0);
    }
    for (entity, target) in targets.iter() {
        cache.targets.insert(entity, *target);
    }
    for (entity, local) in local_transforms.iter() {
        cache.local_transforms.insert(entity, *local);
    }
    for (entity, skeleton_ref, animator, pose, morph_weights, skinning) in controllers.iter() {
        cache.controller_boundaries.insert(entity);
        if !animator.enabled {
            continue;
        }
        if skeleton_ref.skeleton.get().is_none() {
            cache.unready_controller_boundaries.insert(entity);
            continue;
        }
        cache.controllers.insert(
            entity,
            AnimationControllerSnapshot {
                pose: pose.local_transforms.clone(),
                morph_weights: morph_weights.map(|weights| weights.weights.clone()),
                skinning_matrices: skinning.map(|data| data.matrices.clone()),
                import_scale: 1.0,
            },
        );
    }

    let controller_import_scales: Vec<(Entity, f32)> = cache
        .targets
        .iter()
        .filter(|(_, target)| (target.import_scale - 1.0).abs() > f32::EPSILON)
        .filter_map(|(&entity, target)| {
            nearest_animation_controller_entity(entity, &cache)
                .map(|controller| (controller, target.import_scale))
        })
        .collect();
    for (controller, import_scale) in controller_import_scales {
        if let Some(snapshot) = cache.controllers.get_mut(&controller) {
            snapshot.import_scale = import_scale;
        }
    }
}

pub fn apply_transform_animation_targets(
    mut transforms: Query<TransformAnimationTargetApplyItem<'_>>,
    mut morph_consumers: Query<MorphAnimationConsumerItem<'_>>,
    mut skinning_consumers: Query<SkinningAnimationConsumerItem<'_>>,
    cache: Res<AnimationControllerOutputCache>,
) {
    for (entity, target, local) in transforms.iter_mut() {
        let Some(controller) = nearest_animation_controller(entity, &cache) else {
            continue;
        };
        let Some(transform) = controller.pose.get(target.bone_index as usize) else {
            continue;
        };
        local.position = transform.translation * target.import_scale;
        local.rotation = transform.rotation;
        local.scale = transform.scale * target.import_scale;
    }

    for (entity, weights, _morph_ref) in morph_consumers.iter_mut() {
        let Some(controller) = nearest_animation_controller(entity, &cache) else {
            if has_unready_animation_controller_boundary(entity, &cache) {
                weights.weights.clear();
            }
            continue;
        };
        let Some(controller_weights) = controller.morph_weights.as_ref() else {
            weights.weights.clear();
            continue;
        };
        let target_bone = nearest_animation_target_bone(entity, &cache);
        weights.weights = morph_weights_for_target(controller_weights, target_bone);
    }

    for (entity, data, _skin_ref) in skinning_consumers.iter_mut() {
        let Some((controller_entity, controller)) =
            nearest_animation_controller_entry(entity, &cache)
        else {
            if has_unready_animation_controller_boundary(entity, &cache) {
                data.matrices.clear();
            }
            continue;
        };
        let Some(controller_matrices) = controller.skinning_matrices.as_ref() else {
            data.matrices.clear();
            continue;
        };
        let Some(mesh_model) =
            controller_relative_model_matrix(entity, controller_entity, controller, &cache)
        else {
            data.matrices.clone_from(controller_matrices);
            continue;
        };
        let determinant = mesh_model.determinant();
        if !determinant.is_finite() || determinant.abs() <= f32::EPSILON {
            data.matrices.clone_from(controller_matrices);
            continue;
        }
        let import_conversion = Mat4::from_scale(Vec3::splat(controller.import_scale));
        let mesh_rebase = mesh_model.inverse() * import_conversion;
        data.matrices.clear();
        data.matrices.extend(
            controller_matrices
                .iter()
                .map(|matrix| mesh_rebase * *matrix),
        );
    }
}

fn controller_relative_model_matrix(
    entity: Entity,
    controller_entity: Entity,
    controller: &AnimationControllerSnapshot,
    cache: &AnimationControllerOutputCache,
) -> Option<Mat4> {
    let mut chain = Vec::new();
    let mut current = entity;
    let mut depth = 0usize;
    while current != controller_entity {
        chain.push(current);
        current = *cache.parents.get(&current)?;
        depth += 1;
        if depth > cache.parents.len() {
            return None;
        }
    }

    let mut model = Mat4::IDENTITY;
    for entity in chain.into_iter().rev() {
        let local = if let Some(target) = cache.targets.get(&entity) {
            let pose = controller.pose.get(target.bone_index as usize)?;
            Mat4::from_scale_rotation_translation(
                pose.scale * target.import_scale,
                pose.rotation,
                pose.translation * target.import_scale,
            )
        } else {
            local_transform_to_mat4(*cache.local_transforms.get(&entity)?)
        };
        model *= local;
    }
    Some(model)
}

fn morph_weights_for_target(
    controller_weights: &[(String, f32)],
    target_bone: Option<u16>,
) -> Vec<(String, f32)> {
    controller_weights
        .iter()
        .filter_map(
            |(name, weight)| match parse_scoped_morph_target_name(name) {
                Some((bone, name)) if Some(bone) == target_bone => {
                    Some((name.to_string(), *weight))
                }
                Some(_) => None,
                None => Some((name.clone(), *weight)),
            },
        )
        .collect()
}

fn nearest_animation_target_bone(
    entity: Entity,
    cache: &AnimationControllerOutputCache,
) -> Option<u16> {
    let mut current = Some(entity);
    let mut depth = 0usize;
    while let Some(candidate) = current {
        if let Some(target) = cache.targets.get(&candidate) {
            return Some(target.bone_index);
        }
        if cache.controller_boundaries.contains(&candidate) {
            return None;
        }
        current = cache.parents.get(&candidate).copied();
        depth += 1;
        if depth > cache.parents.len() {
            return None;
        }
    }
    None
}

fn nearest_animation_controller<'a>(
    entity: Entity,
    cache: &'a AnimationControllerOutputCache,
) -> Option<&'a AnimationControllerSnapshot> {
    nearest_animation_controller_entry(entity, cache).map(|(_, controller)| controller)
}

fn nearest_animation_controller_entity(
    entity: Entity,
    cache: &AnimationControllerOutputCache,
) -> Option<Entity> {
    nearest_animation_controller_entry(entity, cache).map(|(entity, _)| entity)
}

fn nearest_animation_controller_entry<'a>(
    entity: Entity,
    cache: &'a AnimationControllerOutputCache,
) -> Option<(Entity, &'a AnimationControllerSnapshot)> {
    let mut current = cache.parents.get(&entity).copied();
    let mut depth = 0usize;
    while let Some(ancestor) = current {
        if let Some(controller) = cache.controllers.get(&ancestor) {
            return Some((ancestor, controller));
        }
        if cache.controller_boundaries.contains(&ancestor) {
            return None;
        }
        current = cache.parents.get(&ancestor).copied();
        depth += 1;
        if depth > cache.parents.len() {
            return None;
        }
    }
    None
}

fn has_unready_animation_controller_boundary(
    entity: Entity,
    cache: &AnimationControllerOutputCache,
) -> bool {
    let mut current = cache.parents.get(&entity).copied();
    let mut depth = 0usize;
    while let Some(ancestor) = current {
        if cache.controller_boundaries.contains(&ancestor) {
            return cache.unready_controller_boundaries.contains(&ancestor);
        }
        current = cache.parents.get(&ancestor).copied();
        depth += 1;
        if depth > cache.parents.len() {
            return false;
        }
    }
    false
}

/// Copy evaluated animation skinning into render-visible skinned mesh data.
///
/// `SkinningData` is produced by animation evaluation; `SkinRef` supplies the
/// per-vertex influences imported with the mesh. The render pipeline consumes
/// the resulting `SkinnedMeshRenderer` when building draw lists.
pub fn sync_skinned_mesh_renderers(
    mut query: Query<SkinnedMeshSyncItem<'_>>,
    server: Res<AssetServer>,
) {
    for (skin_ref, skinning, renderer) in query.iter_mut() {
        let skin_id = skin_ref.skin.id();
        if skin_id == AssetId::NIL {
            renderer.influences.clear();
            renderer.skin_matrices.clear();
            continue;
        }

        if skin_ref.skin.get().is_none() {
            if let Some(handle) = server.get_handle::<Skin>(skin_id) {
                skin_ref.skin = handle;
            } else if skin_ref.skin.state() == HandleState::NotLoaded
                && server.has_catalog_entry(skin_id)
            {
                skin_ref.skin = server.load::<Skin>(skin_id);
            }
        }

        let Some(skin) = skin_ref.skin.get() else {
            renderer.influences.clear();
            renderer.skin_matrices.clear();
            continue;
        };
        renderer.skin_matrices = skinning.matrices.clone();
        renderer.influences = skin
            .influences
            .iter()
            .map(|influence| RenderSkinInfluence {
                joints: influence.joints,
                weights: influence.weights,
            })
            .collect();
    }
}

/// Resolve morph target weights into render-visible vertex data.
///
/// Skinned meshes keep the accumulated morph deltas on `SkinnedMeshRenderer`
/// so skinning can apply them before bone matrices. Static meshes publish a
/// per-entity vertex-buffer override for the render collector.
pub fn sync_morph_targets_to_render(
    mut query: Query<MorphTargetSyncItem<'_>>,
    server: Res<AssetServer>,
    gpu: Option<Res<GpuDevice>>,
    mut buffers: Option<ResMut<BufferStore>>,
    mut vertex_overrides: Option<ResMut<MeshVertexOverrideStore>>,
) {
    for (entity, morph_ref, weights, mesh_filter, skinned_renderer) in query.iter_mut() {
        let morph_id = morph_ref.morphs.id();
        if morph_id == AssetId::NIL || weights.is_empty() {
            clear_morph_output(
                entity,
                skinned_renderer,
                vertex_overrides.as_deref_mut(),
                buffers.as_deref_mut(),
            );
            continue;
        }

        if morph_ref.morphs.get().is_none() {
            if let Some(handle) = server.get_handle::<MorphTargetData>(morph_id) {
                morph_ref.morphs = handle;
            } else if morph_ref.morphs.state() == HandleState::NotLoaded
                && server.has_catalog_entry(morph_id)
            {
                morph_ref.morphs = server.load::<MorphTargetData>(morph_id);
            }
        }
        let Some(morphs) = morph_ref.morphs.get() else {
            clear_morph_output(
                entity,
                skinned_renderer,
                vertex_overrides.as_deref_mut(),
                buffers.as_deref_mut(),
            );
            continue;
        };

        let vertex_count = morphs.vertex_count as usize;
        let Some((position_deltas, normal_deltas)) =
            accumulate_morph_deltas(&morphs, weights, vertex_count)
        else {
            clear_morph_output(
                entity,
                skinned_renderer,
                vertex_overrides.as_deref_mut(),
                buffers.as_deref_mut(),
            );
            continue;
        };

        if let Some(renderer) = skinned_renderer {
            destroy_morph_vertex_override(
                entity,
                vertex_overrides.as_deref_mut(),
                buffers.as_deref_mut(),
            );
            renderer.morph_position_deltas = position_deltas;
            renderer.morph_normal_deltas = normal_deltas;
            continue;
        }

        if mesh_filter.mesh.get().is_none() {
            let mesh_id = mesh_filter.mesh.id();
            if let Some(handle) = server.get_handle::<Mesh>(mesh_id) {
                mesh_filter.mesh = handle;
            } else if mesh_filter.mesh.state() == HandleState::NotLoaded
                && server.has_catalog_entry(mesh_id)
            {
                mesh_filter.mesh = server.load::<Mesh>(mesh_id);
            }
        }
        let Some(mesh) = mesh_filter.mesh.get() else {
            destroy_morph_vertex_override(
                entity,
                vertex_overrides.as_deref_mut(),
                buffers.as_deref_mut(),
            );
            continue;
        };
        let Some(vertex_bytes) =
            build_morphed_vertex_bytes(&mesh, &position_deltas, &normal_deltas)
        else {
            destroy_morph_vertex_override(
                entity,
                vertex_overrides.as_deref_mut(),
                buffers.as_deref_mut(),
            );
            continue;
        };
        if gpu.is_none() || buffers.is_none() || vertex_overrides.is_none() {
            destroy_morph_vertex_override(
                entity,
                vertex_overrides.as_deref_mut(),
                buffers.as_deref_mut(),
            );
            continue;
        }
        let gpu = gpu.as_deref().expect("GPU checked above");
        let buffers = buffers.as_deref_mut().expect("buffer store checked above");
        let overrides = vertex_overrides
            .as_deref_mut()
            .expect("vertex overrides checked above");
        if let Some(previous) = overrides.remove(entity) {
            let _ = buffers.destroy(previous);
        }
        let handle = buffers.create_init(
            gpu,
            "morphed_mesh_vertices",
            &vertex_bytes,
            BufferUsages::VERTEX,
        );
        overrides.insert(entity, handle);
    }
}

fn clear_morph_output(
    entity: Entity,
    renderer: Option<&mut SkinnedMeshRenderer>,
    overrides: Option<&mut MeshVertexOverrideStore>,
    buffers: Option<&mut BufferStore>,
) {
    if let Some(renderer) = renderer {
        renderer.morph_position_deltas.clear();
        renderer.morph_normal_deltas.clear();
    }
    destroy_morph_vertex_override(entity, overrides, buffers);
}

fn destroy_morph_vertex_override(
    entity: Entity,
    overrides: Option<&mut MeshVertexOverrideStore>,
    buffers: Option<&mut BufferStore>,
) {
    let Some(handle) = overrides.and_then(|overrides| overrides.remove(entity)) else {
        return;
    };
    if let Some(buffers) = buffers {
        let _ = buffers.destroy(handle);
    }
}

fn accumulate_morph_deltas(
    morphs: &MorphTargetData,
    weights: &MorphWeights,
    vertex_count: usize,
) -> Option<(Vec<[f32; 3]>, Vec<[f32; 3]>)> {
    let mut position_deltas = vec![[0.0, 0.0, 0.0]; vertex_count];
    let mut normal_deltas = vec![[0.0, 0.0, 0.0]; vertex_count];
    let mut any_weight = false;
    for (target_name, weight) in &weights.weights {
        if !weight.is_finite() || weight.abs() <= f32::EPSILON {
            continue;
        }
        let Some(target) = morphs
            .targets
            .iter()
            .find(|target| target.name == *target_name)
        else {
            continue;
        };
        if target.position_deltas.len() != vertex_count
            || (!target.normal_deltas.is_empty() && target.normal_deltas.len() != vertex_count)
        {
            return None;
        }
        any_weight = true;
        for index in 0..vertex_count {
            add_weighted_delta(
                &mut position_deltas[index],
                target.position_deltas[index],
                *weight,
            );
            if let Some(delta) = target.normal_deltas.get(index) {
                add_weighted_delta(&mut normal_deltas[index], *delta, *weight);
            }
        }
    }
    any_weight.then_some((position_deltas, normal_deltas))
}

fn add_weighted_delta(out: &mut [f32; 3], delta: [f32; 3], weight: f32) {
    out[0] += delta[0] * weight;
    out[1] += delta[1] * weight;
    out[2] += delta[2] * weight;
}

fn build_morphed_vertex_bytes(
    mesh: &Mesh,
    position_deltas: &[[f32; 3]],
    normal_deltas: &[[f32; 3]],
) -> Option<Vec<u8>> {
    let vertex_count = mesh.positions.len();
    if position_deltas.len() != vertex_count {
        return None;
    }
    if matches!(
        mesh.vertex_format,
        VertexFormat::PositionNormal | VertexFormat::PositionNormalUv
    ) && (mesh.normals.len() != vertex_count || normal_deltas.len() != vertex_count)
    {
        return None;
    }
    if mesh.vertex_format == VertexFormat::PositionNormalUv && mesh.uvs.len() != vertex_count {
        return None;
    }

    let mut bytes = Vec::with_capacity(mesh.interleaved_vertex_data().len());
    for index in 0..vertex_count {
        push_f32x3_bytes(
            &mut bytes,
            add_vec3_array(mesh.positions[index], position_deltas[index]),
        );
        if matches!(
            mesh.vertex_format,
            VertexFormat::PositionNormal | VertexFormat::PositionNormalUv
        ) {
            let normal =
                glam::Vec3::from_array(add_vec3_array(mesh.normals[index], normal_deltas[index]));
            let normal = normal.try_normalize().unwrap_or(glam::Vec3::Y);
            push_f32x3_bytes(&mut bytes, normal.to_array());
        }
        if mesh.vertex_format == VertexFormat::PositionNormalUv {
            push_f32x2_bytes(&mut bytes, mesh.uvs[index]);
            push_f32x4_bytes(
                &mut bytes,
                mesh.colors
                    .get(index)
                    .copied()
                    .unwrap_or([1.0, 1.0, 1.0, 1.0]),
            );
        }
    }
    Some(bytes)
}

fn add_vec3_array(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}

fn push_f32x3_bytes(bytes: &mut Vec<u8>, values: [f32; 3]) {
    for value in values {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
}

fn push_f32x2_bytes(bytes: &mut Vec<u8>, values: [f32; 2]) {
    for value in values {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
}

fn push_f32x4_bytes(bytes: &mut Vec<u8>, values: [f32; 4]) {
    for value in values {
        bytes.extend_from_slice(&value.to_le_bytes());
    }
}

// ---------------------------------------------------------------------------
// root_motion_apply system
// ---------------------------------------------------------------------------

/// Apply root motion deltas to entity transforms.
///
/// Reads [`RootMotionDelta`] produced by animation evaluation and applies it to
/// the entity's `LocalTransform3D` according to the animator's
/// [`RootMotionMode`](crate::root_motion::RootMotionMode).
///
/// Scheduled in `Phase::PreRender` as `"RootMotionApply"`, after
/// `AnimEvaluate`.
pub fn root_motion_apply(mut query: Query<RootMotionApplyItem<'_>>) {
    for (_entity, animator, delta, transform, global) in query.iter_mut() {
        match (transform, global) {
            (Some(transform), _) => {
                apply_root_motion_to_transform(animator.root_motion_mode, delta, transform);
            }
            (None, Some(global)) => {
                apply_root_motion_to_global(animator.root_motion_mode, delta, global);
            }
            (None, None) => {}
        }
    }
}

pub fn apply_root_motion_to_transform(
    mode: RootMotionMode,
    delta: &RootMotionDelta,
    transform: &mut LocalTransform3D,
) {
    if mode != RootMotionMode::Transform {
        return;
    }

    transform.position += transform.rotation * delta.translation;
    transform.rotation = (transform.rotation * delta.rotation).normalize();
}

pub fn apply_root_motion_to_global(
    mode: RootMotionMode,
    delta: &RootMotionDelta,
    transform: &mut GlobalTransform3D,
) {
    if mode != RootMotionMode::Transform {
        return;
    }

    transform.position += transform.rotation * delta.translation;
    transform.rotation = (transform.rotation * delta.rotation).normalize();
}

/// Recompute render-visible globals after animation mutates transforms.
///
/// Socket attachments own their `GlobalTransform3D` directly, so they are treated
/// as world-space roots for this propagation pass.
pub fn animation_transform_propagate(mut query: Query<TransformPropagateItem<'_>>) {
    let mut snapshots = HashMap::new();
    let mut writable_entities = Vec::new();
    for (entity, local, global, parent, socket) in query.iter_mut() {
        let global_value = global.as_ref().map(|transform| **transform);
        if global.is_some() {
            writable_entities.push(entity);
        }
        snapshots.insert(
            entity,
            TransformSnapshot {
                local: local.copied(),
                global: global_value,
                parent: parent.map(|parent| parent.0),
                global_override: socket.is_some(),
            },
        );
    }

    let mut computed = HashMap::new();
    for entity in writable_entities {
        entity_global_transform_from_snapshots(entity, &snapshots, &mut computed, 0);
    }

    for (entity, _local, global, _parent, _socket) in query.iter_mut() {
        let (Some(global), Some(value)) = (global, computed.get(&entity)) else {
            continue;
        };
        *global = *value;
    }
}

// ---------------------------------------------------------------------------
// update_socket_attachments system
// ---------------------------------------------------------------------------

/// Update socket attachment transforms from skeleton bone poses.
///
/// For each entity with a [`SocketAttachment`], compute the model-space
/// transform of the referenced bone and apply the local offset to produce
/// the entity's world-space transform.
///
/// Scheduled in `Phase::PreRender` after root motion. The source pass snapshots
/// skeleton poses and current transforms, then the update pass writes socket
/// `GlobalTransform3D`s before culling and draw-list collection.
pub fn collect_socket_attachment_sources(
    transforms: Query<SocketTransformItem<'_>>,
    skeletons: Query<SocketSourceItem<'_>>,
    mut cache: ResMut<SocketAttachmentCache>,
) {
    let mut snapshots = HashMap::new();
    for (entity, local, global, parent, socket) in transforms.iter() {
        snapshots.insert(
            entity,
            SocketSourceTransformSnapshot {
                local: local.copied(),
                global: global.copied(),
                parent: parent.map(|parent| parent.0),
                socket: socket.cloned(),
            },
        );
    }

    let mut source_snapshots = HashMap::new();
    for (entity, skeleton_ref, pose) in skeletons.iter() {
        let Some(skeleton) = skeleton_ref.skeleton.get() else {
            continue;
        };
        source_snapshots.insert(
            entity,
            SocketSourceSnapshot {
                skeleton,
                pose: pose.local_transforms.clone(),
            },
        );
    }

    cache.sources.clear();
    let mut computed = HashMap::new();
    let mut visiting = HashSet::new();
    for (entity, source) in &source_snapshots {
        let Some(global) = entity_global_transform_for_socket_sources(
            *entity,
            &snapshots,
            &source_snapshots,
            &mut computed,
            &mut visiting,
        ) else {
            continue;
        };
        cache.sources.insert(
            *entity,
            SocketAttachmentSource {
                skeleton: source.skeleton.clone(),
                pose: source.pose.clone(),
                global,
            },
        );
    }
}

pub fn update_socket_attachments(
    mut sockets: Query<SocketUpdateItem<'_>>,
    cache: Res<SocketAttachmentCache>,
) {
    for (_entity, socket, global) in sockets.iter_mut() {
        let Some(source) = cache.sources.get(&socket.skeleton_entity) else {
            continue;
        };
        let Some(socket_global) = compute_socket_global_transform(source, socket) else {
            continue;
        };
        *global = socket_global;
    }
}

fn entity_global_transform_for_socket_sources(
    entity: Entity,
    snapshots: &HashMap<Entity, SocketSourceTransformSnapshot>,
    sources: &HashMap<Entity, SocketSourceSnapshot>,
    computed: &mut HashMap<Entity, GlobalTransform3D>,
    visiting: &mut HashSet<Entity>,
) -> Option<GlobalTransform3D> {
    if let Some(global) = computed.get(&entity) {
        return Some(*global);
    }
    if !visiting.insert(entity) {
        return None;
    }

    let result = (|| {
        let snapshot = snapshots.get(&entity)?;
        if let Some(socket) = &snapshot.socket {
            compute_socket_global_from_snapshots(socket, snapshots, sources, computed, visiting)
        } else if let Some(local) = snapshot.local {
            let local_matrix = local_transform_to_mat4(local);
            if let Some(parent) = snapshot.parent {
                let parent_global = entity_global_transform_for_socket_sources(
                    parent, snapshots, sources, computed, visiting,
                )?;
                Some(global_transform_from_mat4(
                    global_transform_to_mat4(parent_global) * local_matrix,
                ))
            } else {
                Some(global_transform_from_mat4(local_matrix))
            }
        } else {
            snapshot.global
        }
    })();

    visiting.remove(&entity);
    if let Some(global) = result {
        computed.insert(entity, global);
    }
    result
}

fn compute_socket_global_from_snapshots(
    socket: &SocketAttachment,
    snapshots: &HashMap<Entity, SocketSourceTransformSnapshot>,
    sources: &HashMap<Entity, SocketSourceSnapshot>,
    computed: &mut HashMap<Entity, GlobalTransform3D>,
    visiting: &mut HashSet<Entity>,
) -> Option<GlobalTransform3D> {
    let source = sources.get(&socket.skeleton_entity)?;
    if socket.bone_index as usize >= source.skeleton.bone_count as usize {
        return None;
    }

    let skeleton_global = entity_global_transform_for_socket_sources(
        socket.skeleton_entity,
        snapshots,
        sources,
        computed,
        visiting,
    )?;
    let bone_model = compute_model_space_bone(&source.skeleton, &source.pose, socket.bone_index);
    let offset_model = bone_model * socket.local_offset.to_mat4();
    Some(global_transform_from_mat4(
        global_transform_to_mat4(skeleton_global) * offset_model,
    ))
}

fn compute_socket_global_transform(
    source: &SocketAttachmentSource,
    socket: &SocketAttachment,
) -> Option<GlobalTransform3D> {
    if socket.bone_index as usize >= source.skeleton.bone_count as usize {
        return None;
    }

    let bone_model = compute_model_space_bone(&source.skeleton, &source.pose, socket.bone_index);
    let offset_model = bone_model * socket.local_offset.to_mat4();
    Some(global_transform_from_mat4(
        global_transform_to_mat4(source.global) * offset_model,
    ))
}

fn entity_global_transform_from_snapshots(
    entity: Entity,
    snapshots: &HashMap<Entity, TransformSnapshot>,
    computed: &mut HashMap<Entity, GlobalTransform3D>,
    depth: usize,
) -> Option<GlobalTransform3D> {
    if let Some(global) = computed.get(&entity) {
        return Some(*global);
    }
    if depth > snapshots.len() {
        return None;
    }

    let snapshot = snapshots.get(&entity)?;
    let result = if snapshot.global_override {
        snapshot.global
    } else if let Some(local) = snapshot.local {
        let local_matrix = local_transform_to_mat4(local);
        if let Some(parent) = snapshot.parent {
            let parent_global =
                entity_global_transform_from_snapshots(parent, snapshots, computed, depth + 1)?;
            Some(global_transform_from_mat4(
                global_transform_to_mat4(parent_global) * local_matrix,
            ))
        } else {
            Some(global_transform_from_mat4(local_matrix))
        }
    } else {
        snapshot.global
    };

    if let Some(global) = result {
        computed.insert(entity, global);
    }
    result
}

fn local_transform_to_mat4(transform: LocalTransform3D) -> Mat4 {
    Mat4::from_scale_rotation_translation(transform.scale, transform.rotation, transform.position)
}

fn global_transform_to_mat4(transform: GlobalTransform3D) -> Mat4 {
    Mat4::from_scale_rotation_translation(transform.scale, transform.rotation, transform.position)
}

fn global_transform_from_mat4(matrix: Mat4) -> GlobalTransform3D {
    let (scale, rotation, position) = matrix.to_scale_rotation_translation();
    GlobalTransform3D {
        position,
        rotation,
        scale,
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "systems/tests.rs"]
mod tests;
