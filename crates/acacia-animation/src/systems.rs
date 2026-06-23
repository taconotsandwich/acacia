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
use acacia_physics::PhysicsWorld;
use acacia_render::{
    MeshFilter, MeshVertexOverrideStore, SkinInfluence as RenderSkinInfluence, SkinnedMeshRenderer,
};
use glam::Mat4;

use crate::clip::AnimationClip3D;
use crate::components::{Animator3D, PoseOutput, SkeletonRef, SkinRef, SocketAttachment};
use crate::graph::eval::{
    evaluate_detailed_with_instance, ActiveMontageSample, EvalContext, SampledClipRange,
};
use crate::graph::node::CompiledAnimationGraph;
use crate::montage::Montage;
use crate::morph::{MorphTargetData, MorphTargetRef, MorphWeights};
use crate::motion_matching::async_query::MotionMatchAsyncQueries;
use crate::motion_matching::lod::MotionMatchLodConfig;
use crate::pose::PoseArena;
use crate::root_motion::{RootMotionDelta, RootMotionMode};
use crate::skeleton::{BoneTransform, Skeleton};
use crate::skinning::{compute_model_space_bone, compute_skinning_matrices, Skin, SkinningData};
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
    &'a SkeletonRef,
    &'a mut Animator3D,
    &'a mut PoseOutput,
    &'a mut SkinningData,
    Option<&'a mut MorphWeights>,
    Option<&'a GlobalTransform3D>,
    Option<&'a mut RootMotionDelta>,
);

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

#[derive(Default)]
pub struct SocketAttachmentCache {
    sources: HashMap<Entity, SocketAttachmentSource>,
}

impl acacia_core::Resource for SocketAttachmentCache {}

#[derive(Clone)]
struct SocketAttachmentSource {
    skeleton: Arc<Skeleton>,
    pose: Vec<BoneTransform>,
    global: GlobalTransform3D,
}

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
    physics_world: Option<&PhysicsWorld>,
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
    physics_world: Option<Res<PhysicsWorld>>,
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

        // Resolve the skeleton asset handle. Skip if not yet loaded.
        let Some(skeleton_arc) = skeleton_ref.skeleton.get() else {
            clear_root_motion(&mut root_motion);
            continue;
        };
        let skeleton: &Skeleton = &skeleton_arc;

        let Some(graph) = resolve_graph_asset(&server, animator) else {
            write_rest_pose(skeleton, pose_output, skinning);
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
            if let Some(renderer) = skinned_renderer {
                renderer.morph_position_deltas.clear();
                renderer.morph_normal_deltas.clear();
            }
            if let Some(overrides) = vertex_overrides.as_deref_mut() {
                overrides.remove(entity);
            }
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
            continue;
        };

        let vertex_count = morphs.vertex_count as usize;
        let Some((position_deltas, normal_deltas)) =
            accumulate_morph_deltas(&morphs, weights, vertex_count)
        else {
            continue;
        };

        if let Some(renderer) = skinned_renderer {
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
            continue;
        };
        let Some(vertex_bytes) =
            build_morphed_vertex_bytes(&mesh, &position_deltas, &normal_deltas)
        else {
            continue;
        };
        let (Some(gpu), Some(buffers), Some(overrides)) = (
            gpu.as_deref(),
            buffers.as_deref_mut(),
            vertex_overrides.as_deref_mut(),
        ) else {
            continue;
        };
        let handle = buffers.create_init(
            gpu,
            "morphed_mesh_vertices",
            &vertex_bytes,
            BufferUsages::VERTEX,
        );
        overrides.insert(entity, handle);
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
mod tests {
    use super::*;
    use crate::clip::{
        AnimationClip3D, AnimationClip3DLoader, BoneTrack, LoopMode, RootMotionTrack,
    };
    use crate::curve::{AnimationCurve, InterpolationMode, Keyframe};
    use crate::graph::node::{CompiledAnimationGraph, GraphNode, MotionMatchConfig};
    use crate::graph::parameter::ParameterLayout;
    use crate::montage::{BlendCurve, BlendParams, MontageLoader, MontageSection};
    use crate::morph::{MorphTarget, MorphTargetData, MorphTrack, MorphWeights};
    use crate::motion_matching::database::{
        MotionDatabase, MotionDatabaseLoader, PoseFeature, TrajectoryFeature,
    };
    use crate::plugin::AnimationPlugin;
    use crate::skeleton::BoneTransform;
    use crate::sync::SyncGroupConfig;
    use crate::tags::{AnimationTag, TagPayload};
    use acacia_app::{App, MinimalPlugins};
    use acacia_core::{Asset, AssetId, Resource};
    use acacia_ecs::{IntoSystem, System, World};
    use acacia_loader::{
        AssetError, AssetLoader, Handle, HandleState, LoadContext, MemoryProvider, TomlCatalog,
    };
    use glam::{Mat4, Quat, Vec3};
    use serde::Serialize;

    #[derive(Clone)]
    struct TestGraphLoader {
        graph: CompiledAnimationGraph,
    }

    impl AssetLoader for TestGraphLoader {
        type Asset = CompiledAnimationGraph;

        fn load(
            &self,
            _bytes: &[u8],
            _ctx: &mut LoadContext,
        ) -> Result<CompiledAnimationGraph, AssetError> {
            Ok(self.graph.clone())
        }

        fn extensions(&self) -> &[&str] {
            &["acag-test"]
        }
    }

    fn make_test_skeleton(bone_count: u16) -> Skeleton {
        let parent_indices: Vec<i16> = (0..bone_count as i16)
            .map(|i| if i == 0 { -1 } else { i - 1 })
            .collect();

        let rest_pose: Vec<BoneTransform> = (0..bone_count)
            .map(|i| BoneTransform {
                translation: Vec3::new(0.0, if i == 0 { 0.0 } else { 1.0 }, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            })
            .collect();

        Skeleton::new(
            (0..bone_count).map(|i| format!("Bone{i}")).collect(),
            parent_indices,
            rest_pose,
            vec![Mat4::IDENTITY; bone_count as usize],
        )
    }

    fn make_simple_graph() -> CompiledAnimationGraph {
        // A minimal graph: one SampleClip node feeding an Output node.
        CompiledAnimationGraph {
            nodes: vec![
                GraphNode::SampleClip {
                    clip_id: AssetId::NIL,
                    cursor_offset: 0,
                    speed_param: None,
                    out: 0,
                },
                GraphNode::Output { input: 0 },
            ],
            parameter_layout: ParameterLayout::default(),
            clip_references: vec![AssetId::NIL],
            max_concurrent_poses: 4,
            state_size: 4, // 4 bytes for one f32 cursor
            state_metadata: Vec::new(),
        }
    }

    fn add_test_graph_catalog(server: &mut AssetServer, graph_id: AssetId) {
        let catalog = TomlCatalog::from_toml(&format!(
            r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"

[[entries]]
asset_id = "{graph_id}"
type_name = "CompiledAnimationGraph"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["graphs/test.acag-test"]
"#
        ))
        .unwrap();
        server.add_catalog(catalog);
    }

    fn loaded_handle<T: Asset + Resource>(id: AssetId, value: T) -> Handle<T> {
        let handle = Handle::new(id);
        handle.set_loading();
        assert!(handle.set_loaded(value));
        handle
    }

    fn keyframe<T: Serialize>(time: f32, value: T) -> Keyframe<T> {
        Keyframe { time, value }
    }

    fn make_translation_clip(clip_id: AssetId, x_at_one_second: f32) -> AnimationClip3D {
        let mut clip = AnimationClip3D::new(clip_id, 1.0, 30.0);
        clip.loop_mode = LoopMode::Once;
        clip.tracks.push(BoneTrack {
            bone_index: 0,
            translations: AnimationCurve::new(
                vec![
                    keyframe(0.0, Vec3::ZERO),
                    keyframe(1.0, Vec3::new(x_at_one_second, 0.0, 0.0)),
                ],
                InterpolationMode::Linear,
            ),
            rotations: AnimationCurve::new(
                vec![keyframe(0.0, Quat::IDENTITY), keyframe(1.0, Quat::IDENTITY)],
                InterpolationMode::Linear,
            ),
            scales: AnimationCurve::new(
                vec![keyframe(0.0, Vec3::ONE), keyframe(1.0, Vec3::ONE)],
                InterpolationMode::Linear,
            ),
        });
        clip
    }

    fn make_root_motion_clip(clip_id: AssetId, x_at_one_second: f32) -> AnimationClip3D {
        let mut clip = AnimationClip3D::new(clip_id, 1.0, 30.0);
        clip.loop_mode = LoopMode::Once;
        clip.root_motion = Some(RootMotionTrack {
            translations: AnimationCurve::new(
                vec![
                    keyframe(0.0, Vec3::ZERO),
                    keyframe(1.0, Vec3::new(x_at_one_second, 0.0, 0.0)),
                ],
                InterpolationMode::Linear,
            ),
            rotations: AnimationCurve::new(
                vec![keyframe(0.0, Quat::IDENTITY), keyframe(1.0, Quat::IDENTITY)],
                InterpolationMode::Linear,
            ),
        });
        clip
    }

    fn server_with_clips(clips: &[AnimationClip3D]) -> AssetServer {
        let mut server = AssetServer::new();
        server.register_loader(AnimationClip3DLoader);
        for clip in clips {
            let bytes = bincode::serialize(clip).expect("serialize clip");
            let handle = server.load_from_bytes::<AnimationClip3D>(clip.skeleton_id, &bytes);
            assert_eq!(handle.state(), HandleState::Loaded);
        }
        server
    }

    fn add_asset_catalog(server: &mut AssetServer, entries: &[(&str, AssetId, &str)]) {
        let mut catalog = String::from(
            r#"
[[groups]]
id = 1
file = "group.bin"
compression = "none"
"#,
        );
        for (index, (key, asset_id, type_name)) in entries.iter().enumerate() {
            catalog.push_str(&format!(
                r#"
[[entries]]
asset_id = "{asset_id}"
type_name = "{type_name}"
content_group = 1
offset = {index}
compressed_size = 0
uncompressed_size = 0
keys = ["{key}"]
"#
            ));
        }
        server.add_catalog(TomlCatalog::from_toml(&catalog).unwrap());
    }

    #[test]
    fn test_evaluate_single_entity_produces_valid_pose() {
        let skeleton = make_test_skeleton(3);
        let graph = make_simple_graph();
        let layout = &graph.parameter_layout;

        let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, layout);
        let mut pose_output = PoseOutput::new(3);
        let mut skinning = SkinningData {
            matrices: Vec::new(),
        };
        let entity = Entity::new(0, 1);

        evaluate_single_entity(
            &skeleton,
            &graph,
            &mut animator,
            &mut pose_output,
            &mut skinning,
            AnimationEvalOptions {
                dt: 1.0 / 60.0,
                asset_server: None,
            },
            entity,
        );

        // With no loaded clip asset, SampleClip falls back to the rest pose.
        assert_eq!(pose_output.local_transforms.len(), 3);
        for (i, bt) in pose_output.local_transforms.iter().enumerate() {
            assert_eq!(
                *bt, skeleton.rest_pose[i],
                "bone {i} should match rest pose"
            );
        }

        // Skinning matrices should be computed.
        assert_eq!(skinning.matrices.len(), 3);
    }

    #[test]
    fn test_evaluate_single_entity_samples_loaded_clip() {
        let skeleton = make_test_skeleton(2);
        let clip_id = AssetId::new();
        let clip = make_translation_clip(clip_id, 6.0);
        let graph = CompiledAnimationGraph {
            nodes: vec![
                GraphNode::SampleClip {
                    clip_id,
                    cursor_offset: 0,
                    speed_param: None,
                    out: 0,
                },
                GraphNode::Output { input: 0 },
            ],
            parameter_layout: ParameterLayout::default(),
            clip_references: vec![clip_id],
            max_concurrent_poses: 1,
            state_size: 4,
            state_metadata: Vec::new(),
        };
        let mut server = AssetServer::new();
        server.register_loader(AnimationClip3DLoader);
        let bytes = bincode::serialize(&clip).expect("serialize clip");
        let handle = server.load_from_bytes::<AnimationClip3D>(clip_id, &bytes);
        assert_eq!(handle.state(), HandleState::Loaded);

        let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &graph.parameter_layout);
        let mut pose_output = PoseOutput::new(2);
        let mut skinning = SkinningData {
            matrices: Vec::new(),
        };
        let entity = Entity::new(0, 1);

        evaluate_single_entity(
            &skeleton,
            &graph,
            &mut animator,
            &mut pose_output,
            &mut skinning,
            AnimationEvalOptions {
                dt: 0.5,
                asset_server: Some(&server),
            },
            entity,
        );

        assert!((pose_output.local_transforms[0].translation.x - 3.0).abs() < 1e-5);
        assert_eq!(pose_output.local_transforms[1], skeleton.rest_pose[1]);
        assert_eq!(skinning.matrices.len(), 2);
    }

    #[test]
    fn test_evaluate_single_entity_blends_morph_weights_from_output_graph() {
        let skeleton = make_test_skeleton(1);
        let clip_a_id = AssetId::new();
        let clip_b_id = AssetId::new();
        let mut clip_a = make_translation_clip(clip_a_id, 0.0);
        let mut clip_b = make_translation_clip(clip_b_id, 0.0);
        clip_a.morph_tracks.push(MorphTrack {
            target_name: "Smile".to_string(),
            weights: AnimationCurve::new(
                vec![keyframe(0.0, 0.2_f32), keyframe(1.0, 0.2_f32)],
                InterpolationMode::Linear,
            ),
        });
        clip_b.morph_tracks.push(MorphTrack {
            target_name: "Smile".to_string(),
            weights: AnimationCurve::new(
                vec![keyframe(0.0, 1.0_f32), keyframe(1.0, 1.0_f32)],
                InterpolationMode::Linear,
            ),
        });
        let server = server_with_clips(&[clip_a, clip_b]);
        let mut layout = ParameterLayout::default();
        layout.float_names.insert("blend".to_string(), 0);
        let graph = CompiledAnimationGraph {
            nodes: vec![
                GraphNode::SampleClip {
                    clip_id: clip_a_id,
                    cursor_offset: 0,
                    speed_param: None,
                    out: 0,
                },
                GraphNode::SampleClip {
                    clip_id: clip_b_id,
                    cursor_offset: 4,
                    speed_param: None,
                    out: 1,
                },
                GraphNode::Blend {
                    a: 0,
                    b: 1,
                    alpha_param: 0,
                    out: 2,
                },
                GraphNode::Output { input: 2 },
            ],
            parameter_layout: layout.clone(),
            clip_references: vec![clip_a_id, clip_b_id],
            max_concurrent_poses: 3,
            state_size: 8,
            state_metadata: Vec::new(),
        };
        let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
        animator.parameters.floats[0] = 0.25;
        let mut pose_output = PoseOutput::new(1);
        let mut skinning = SkinningData {
            matrices: Vec::new(),
        };
        let mut morph_weights = MorphWeights::default();

        evaluate_single_entity_with_outputs(
            &skeleton,
            &graph,
            &mut animator,
            AnimationEvalTargets {
                pose_output: &mut pose_output,
                skinning: &mut skinning,
                root_motion: None,
                morph_weights: Some(&mut morph_weights),
            },
            AnimationEvalOptions {
                dt: 0.5,
                asset_server: Some(&server),
            },
            Entity::new(0, 1),
        );

        let weight = morph_weights.get_weight("Smile");
        assert!((weight - 0.4).abs() < 1e-5);
    }

    #[test]
    fn test_accumulate_morph_deltas_uses_named_weights() {
        let morphs = MorphTargetData {
            vertex_count: 2,
            targets: vec![
                MorphTarget {
                    name: "Smile".to_string(),
                    position_deltas: vec![[1.0, 0.0, 0.0], [0.0, 2.0, 0.0]],
                    normal_deltas: vec![[0.0, 0.5, 0.0], [0.0, 0.0, 0.5]],
                },
                MorphTarget {
                    name: "Blink".to_string(),
                    position_deltas: vec![[0.0, 0.0, 4.0], [0.0, 0.0, 8.0]],
                    normal_deltas: vec![[0.0, 0.0, 0.0], [0.0, 0.0, 0.0]],
                },
            ],
        };
        let mut weights = MorphWeights::new();
        weights.set_weight("Smile", 0.25);
        weights.set_weight("Blink", 0.5);

        let (positions, normals) = accumulate_morph_deltas(&morphs, &weights, 2).unwrap();

        assert_eq!(positions[0], [0.25, 0.0, 2.0]);
        assert_eq!(positions[1], [0.0, 0.5, 4.0]);
        assert_eq!(normals[0], [0.0, 0.125, 0.0]);
        assert_eq!(normals[1], [0.0, 0.0, 0.125]);
    }

    #[test]
    fn test_evaluate_single_entity_updates_animation_tags_from_sampled_clips() {
        let skeleton = make_test_skeleton(1);
        let clip_id = AssetId::new();
        let mut clip = make_translation_clip(clip_id, 4.0);
        clip.tags.push(AnimationTag {
            name: "attack".to_string(),
            start_time: 0.25,
            end_time: 0.75,
            payload: TagPayload::None,
        });
        let server = server_with_clips(&[clip]);
        let graph = CompiledAnimationGraph {
            nodes: vec![
                GraphNode::SampleClip {
                    clip_id,
                    cursor_offset: 0,
                    speed_param: None,
                    out: 0,
                },
                GraphNode::Output { input: 0 },
            ],
            parameter_layout: ParameterLayout::default(),
            clip_references: vec![clip_id],
            max_concurrent_poses: 1,
            state_size: 4,
            state_metadata: Vec::new(),
        };

        let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &graph.parameter_layout);
        let mut pose_output = PoseOutput::new(1);
        let mut skinning = SkinningData {
            matrices: Vec::new(),
        };

        evaluate_single_entity(
            &skeleton,
            &graph,
            &mut animator,
            &mut pose_output,
            &mut skinning,
            AnimationEvalOptions {
                dt: 0.5,
                asset_server: Some(&server),
            },
            Entity::new(0, 1),
        );
        assert!(animator.is_tag_active("attack"));

        evaluate_single_entity(
            &skeleton,
            &graph,
            &mut animator,
            &mut pose_output,
            &mut skinning,
            AnimationEvalOptions {
                dt: 0.5,
                asset_server: Some(&server),
            },
            Entity::new(0, 1),
        );
        assert!(!animator.is_tag_active("attack"));
    }

    #[test]
    fn test_runtime_montage_tags_root_motion_and_pose_integrate() {
        let skeleton = make_test_skeleton(1);
        let source_id = AssetId::new();
        let montage_clip_id = AssetId::new();
        let montage_id = AssetId::new();
        let source = make_translation_clip(source_id, 0.0);
        let mut montage_clip = make_root_motion_clip(montage_clip_id, 4.0);
        montage_clip.tracks.push(BoneTrack {
            bone_index: 0,
            translations: AnimationCurve::new(
                vec![
                    keyframe(0.0, Vec3::ZERO),
                    keyframe(1.0, Vec3::new(4.0, 0.0, 0.0)),
                ],
                InterpolationMode::Linear,
            ),
            rotations: AnimationCurve::new(
                vec![keyframe(0.0, Quat::IDENTITY), keyframe(1.0, Quat::IDENTITY)],
                InterpolationMode::Linear,
            ),
            scales: AnimationCurve::new(
                vec![keyframe(0.0, Vec3::ONE), keyframe(1.0, Vec3::ONE)],
                InterpolationMode::Linear,
            ),
        });
        montage_clip.tags.push(AnimationTag {
            name: "attack".to_string(),
            start_time: 0.25,
            end_time: 0.75,
            payload: TagPayload::None,
        });
        let montage = Montage {
            slot: "UpperBody".to_string(),
            sections: vec![MontageSection {
                name: "Attack".to_string(),
                clip_id: montage_clip_id,
                clip_start: 0.0,
                clip_end: 1.0,
                next_section: None,
                speed: 1.0,
            }],
            duration: 1.0,
            blend_in: BlendParams {
                duration: 0.0,
                curve: BlendCurve::Linear,
            },
            blend_out: BlendParams {
                duration: 0.0,
                curve: BlendCurve::Linear,
            },
            blend_out_trigger: 0.0,
            root_motion: true,
            tags: Vec::new(),
        };

        let mut server = AssetServer::new();
        server.register_loader(AnimationClip3DLoader);
        server.register_loader(MontageLoader);
        add_asset_catalog(
            &mut server,
            &[
                ("clips/source.acaciadata", source_id, "AnimationClip3D"),
                (
                    "clips/montage.acaciadata",
                    montage_clip_id,
                    "AnimationClip3D",
                ),
                ("montages/attack.acmontage", montage_id, "Montage"),
            ],
        );
        for clip in [&source, &montage_clip] {
            let bytes = bincode::serialize(clip).expect("serialize clip");
            let handle = server.load_from_bytes::<AnimationClip3D>(clip.skeleton_id, &bytes);
            assert_eq!(handle.state(), HandleState::Loaded);
        }
        let montage_bytes = bincode::serialize(&montage).expect("serialize montage");
        let montage_handle = server.load_from_bytes::<Montage>(montage_id, &montage_bytes);
        server.process_dependencies();
        assert_eq!(montage_handle.state(), HandleState::Loaded);

        let graph = CompiledAnimationGraph {
            nodes: vec![
                GraphNode::SampleClip {
                    clip_id: source_id,
                    cursor_offset: 0,
                    speed_param: None,
                    out: 0,
                },
                GraphNode::MontageSlot {
                    slot_name: "UpperBody".to_string(),
                    source: 0,
                    out: 1,
                    mask: None,
                },
                GraphNode::Output { input: 1 },
            ],
            parameter_layout: ParameterLayout::default(),
            clip_references: vec![source_id, montage_clip_id],
            max_concurrent_poses: 2,
            state_size: 4,
            state_metadata: Vec::new(),
        };

        let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &graph.parameter_layout);
        animator.play_montage(&montage, montage_id, 1.0);
        let mut pose_output = PoseOutput::new(1);
        let mut skinning = SkinningData {
            matrices: Vec::new(),
        };
        let mut root_motion = RootMotionDelta::default();

        evaluate_single_entity_with_outputs(
            &skeleton,
            &graph,
            &mut animator,
            AnimationEvalTargets {
                pose_output: &mut pose_output,
                skinning: &mut skinning,
                root_motion: Some(&mut root_motion),
                morph_weights: None,
            },
            AnimationEvalOptions {
                dt: 0.5,
                asset_server: Some(&server),
            },
            Entity::new(0, 1),
        );

        assert!(animator.is_tag_active("attack"));
        assert!((pose_output.local_transforms[0].translation.x - 2.0).abs() < 1e-5);
        assert!((root_motion.translation.x - 2.0).abs() < 1e-5);
    }

    #[test]
    fn test_runtime_motion_match_uses_lod_query_rate() {
        let skeleton = make_test_skeleton(1);
        let clip_id = AssetId::new();
        let db_id = AssetId::new();
        let clip = make_translation_clip(clip_id, 4.0);
        let database = MotionDatabase {
            skeleton_id: AssetId::NIL,
            clip_ids: vec![clip_id],
            pose_features: vec![PoseFeature::default()],
            trajectory_features: vec![TrajectoryFeature::default()],
            clip_indices: vec![0],
            clip_times: vec![0.0],
            tags: vec![0],
            tag_names: Vec::new(),
            sample_rate: 30.0,
            frame_count: 1,
        };

        let mut server = AssetServer::new();
        server.register_loader(AnimationClip3DLoader);
        server.register_loader(MotionDatabaseLoader);
        add_asset_catalog(
            &mut server,
            &[
                ("clips/motion.acaciadata", clip_id, "AnimationClip3D"),
                ("motion/database.acmotiondb", db_id, "MotionDatabase"),
            ],
        );
        let clip_bytes = bincode::serialize(&clip).expect("serialize clip");
        let clip_handle = server.load_from_bytes::<AnimationClip3D>(clip_id, &clip_bytes);
        assert_eq!(clip_handle.state(), HandleState::Loaded);
        let database_bytes = bincode::serialize(&database).expect("serialize motion database");
        let database_handle = server.load_from_bytes::<MotionDatabase>(db_id, &database_bytes);
        server.process_dependencies();
        assert_eq!(database_handle.state(), HandleState::Loaded);

        let graph = CompiledAnimationGraph {
            nodes: vec![
                GraphNode::MotionMatch {
                    db_id,
                    config: MotionMatchConfig {
                        pose_weight: 1.0,
                        trajectory_weight: 1.0,
                        query_rate: 1,
                        inertialize_duration: 0.0,
                        change_threshold: 0.0,
                        async_queries: false,
                    },
                    state_offset: 0,
                    out: 0,
                },
                GraphNode::Output { input: 0 },
            ],
            parameter_layout: ParameterLayout::default(),
            clip_references: vec![clip_id],
            max_concurrent_poses: 1,
            state_size: 16,
            state_metadata: Vec::new(),
        };
        let lod_config = MotionMatchLodConfig {
            lod0_query_rate: 1,
            lod1_query_rate: 4,
            lod2_fallback: true,
        };
        let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &graph.parameter_layout);
        let mut pose_output = PoseOutput::new(1);
        let mut skinning = SkinningData {
            matrices: Vec::new(),
        };

        evaluate_single_entity_with_runtime(
            &skeleton,
            &graph,
            &mut animator,
            AnimationEvalTargets {
                pose_output: &mut pose_output,
                skinning: &mut skinning,
                root_motion: None,
                morph_weights: None,
            },
            AnimationEvalOptions {
                dt: 0.5,
                asset_server: Some(&server),
            },
            Entity::new(0, 1),
            None,
            None,
            None,
            1,
            Some(&lod_config),
            None,
        );

        let query_counter = u16::from_le_bytes([
            animator.graph_instance.state[14],
            animator.graph_instance.state[15],
        ]);
        assert_eq!(query_counter, 3);
        assert!((pose_output.local_transforms[0].translation.x - 2.0).abs() < 1e-5);
    }

    #[test]
    fn test_evaluate_single_entity_keeps_raw_cursor_for_pingpong_clip() {
        let skeleton = make_test_skeleton(1);
        let clip_id = AssetId::new();
        let mut clip = make_translation_clip(clip_id, 10.0);
        clip.loop_mode = LoopMode::PingPong;
        let graph = CompiledAnimationGraph {
            nodes: vec![
                GraphNode::SampleClip {
                    clip_id,
                    cursor_offset: 0,
                    speed_param: None,
                    out: 0,
                },
                GraphNode::Output { input: 0 },
            ],
            parameter_layout: ParameterLayout::default(),
            clip_references: vec![clip_id],
            max_concurrent_poses: 1,
            state_size: 4,
            state_metadata: Vec::new(),
        };
        let mut server = AssetServer::new();
        server.register_loader(AnimationClip3DLoader);
        let bytes = bincode::serialize(&clip).expect("serialize clip");
        let handle = server.load_from_bytes::<AnimationClip3D>(clip_id, &bytes);
        assert_eq!(handle.state(), HandleState::Loaded);

        let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &graph.parameter_layout);
        let mut pose_output = PoseOutput::new(1);
        let mut skinning = SkinningData {
            matrices: Vec::new(),
        };
        let entity = Entity::new(0, 1);

        evaluate_single_entity(
            &skeleton,
            &graph,
            &mut animator,
            &mut pose_output,
            &mut skinning,
            AnimationEvalOptions {
                dt: 1.25,
                asset_server: Some(&server),
            },
            entity,
        );

        let cursor_bytes: [u8; 4] = animator.graph_instance.state[0..4].try_into().unwrap();
        let cursor = f32::from_le_bytes(cursor_bytes);
        assert!((cursor - 1.25).abs() < 1e-6);
        assert!((pose_output.local_transforms[0].translation.x - 7.5).abs() < 1e-5);
    }

    #[test]
    fn test_evaluate_single_entity_writes_root_motion_delta() {
        let skeleton = make_test_skeleton(1);
        let clip_id = AssetId::new();
        let clip = make_root_motion_clip(clip_id, 4.0);
        let server = server_with_clips(&[clip]);
        let graph = CompiledAnimationGraph {
            nodes: vec![
                GraphNode::SampleClip {
                    clip_id,
                    cursor_offset: 0,
                    speed_param: None,
                    out: 0,
                },
                GraphNode::Output { input: 0 },
            ],
            parameter_layout: ParameterLayout::default(),
            clip_references: vec![clip_id],
            max_concurrent_poses: 1,
            state_size: 4,
            state_metadata: Vec::new(),
        };

        let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &graph.parameter_layout);
        let mut pose_output = PoseOutput::new(1);
        let mut skinning = SkinningData {
            matrices: Vec::new(),
        };
        let mut root_motion = RootMotionDelta::default();

        evaluate_single_entity_with_outputs(
            &skeleton,
            &graph,
            &mut animator,
            AnimationEvalTargets {
                pose_output: &mut pose_output,
                skinning: &mut skinning,
                root_motion: Some(&mut root_motion),
                morph_weights: None,
            },
            AnimationEvalOptions {
                dt: 0.5,
                asset_server: Some(&server),
            },
            Entity::new(0, 1),
        );

        assert!((root_motion.translation.x - 2.0).abs() < 1e-5);
        assert_eq!(root_motion.rotation, Quat::IDENTITY);
        assert_eq!(pose_output.local_transforms[0].translation, Vec3::ZERO);
    }

    #[test]
    fn test_evaluate_single_entity_writes_full_loop_root_motion_delta() {
        let skeleton = make_test_skeleton(1);
        let clip_id = AssetId::new();
        let mut clip = make_root_motion_clip(clip_id, 1.0);
        clip.loop_mode = LoopMode::Loop;
        let server = server_with_clips(&[clip]);
        let graph = CompiledAnimationGraph {
            nodes: vec![
                GraphNode::SampleClip {
                    clip_id,
                    cursor_offset: 0,
                    speed_param: None,
                    out: 0,
                },
                GraphNode::Output { input: 0 },
            ],
            parameter_layout: ParameterLayout::default(),
            clip_references: vec![clip_id],
            max_concurrent_poses: 1,
            state_size: 4,
            state_metadata: Vec::new(),
        };

        let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &graph.parameter_layout);
        let mut pose_output = PoseOutput::new(1);
        let mut skinning = SkinningData {
            matrices: Vec::new(),
        };
        let mut root_motion = RootMotionDelta::default();

        evaluate_single_entity_with_outputs(
            &skeleton,
            &graph,
            &mut animator,
            AnimationEvalTargets {
                pose_output: &mut pose_output,
                skinning: &mut skinning,
                root_motion: Some(&mut root_motion),
                morph_weights: None,
            },
            AnimationEvalOptions {
                dt: 1.0,
                asset_server: Some(&server),
            },
            Entity::new(0, 1),
        );

        assert!((root_motion.translation.x - 1.0).abs() < 1e-5);
    }

    #[test]
    fn test_evaluate_single_entity_blend_space_1d_blends_root_motion_delta() {
        let skeleton = make_test_skeleton(1);
        let slow_id = AssetId::new();
        let fast_id = AssetId::new();
        let slow = make_root_motion_clip(slow_id, 2.0);
        let fast = make_root_motion_clip(fast_id, 6.0);
        let server = server_with_clips(&[slow, fast]);

        let mut layout = ParameterLayout::default();
        layout.float_names.insert("speed".into(), 0);
        let graph = CompiledAnimationGraph {
            nodes: vec![
                GraphNode::BlendSpace1D {
                    entries: vec![
                        crate::graph::node::BlendEntry1D {
                            position: 0.0,
                            clip_id: slow_id,
                            cursor_offset: 0,
                        },
                        crate::graph::node::BlendEntry1D {
                            position: 1.0,
                            clip_id: fast_id,
                            cursor_offset: 4,
                        },
                    ],
                    param: 0,
                    sync: None,
                    out: 0,
                },
                GraphNode::Output { input: 0 },
            ],
            parameter_layout: layout.clone(),
            clip_references: vec![slow_id, fast_id],
            max_concurrent_poses: 1,
            state_size: 8,
            state_metadata: Vec::new(),
        };

        let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
        assert!(animator.set_float(&layout, "speed", 0.5));
        let mut pose_output = PoseOutput::new(1);
        let mut skinning = SkinningData {
            matrices: Vec::new(),
        };
        let mut root_motion = RootMotionDelta::default();

        evaluate_single_entity_with_outputs(
            &skeleton,
            &graph,
            &mut animator,
            AnimationEvalTargets {
                pose_output: &mut pose_output,
                skinning: &mut skinning,
                root_motion: Some(&mut root_motion),
                morph_weights: None,
            },
            AnimationEvalOptions {
                dt: 0.5,
                asset_server: Some(&server),
            },
            Entity::new(0, 1),
        );

        assert!((root_motion.translation.x - 2.0).abs() < 1e-5);
    }

    #[test]
    fn test_evaluate_single_entity_blend_space_2d_blends_root_motion_delta() {
        let skeleton = make_test_skeleton(1);
        let left_id = AssetId::new();
        let right_id = AssetId::new();
        let left = make_root_motion_clip(left_id, 2.0);
        let right = make_root_motion_clip(right_id, 6.0);
        let server = server_with_clips(&[left, right]);

        let mut layout = ParameterLayout::default();
        layout.float_names.insert("x".into(), 0);
        layout.float_names.insert("y".into(), 1);
        let graph = CompiledAnimationGraph {
            nodes: vec![
                GraphNode::BlendSpace2D {
                    entries: vec![
                        crate::graph::node::BlendEntry2D {
                            position: [0.0, 0.0],
                            clip_id: left_id,
                            cursor_offset: 0,
                        },
                        crate::graph::node::BlendEntry2D {
                            position: [1.0, 0.0],
                            clip_id: right_id,
                            cursor_offset: 4,
                        },
                    ],
                    param_x: 0,
                    param_y: 1,
                    sync: None,
                    out: 0,
                },
                GraphNode::Output { input: 0 },
            ],
            parameter_layout: layout.clone(),
            clip_references: vec![left_id, right_id],
            max_concurrent_poses: 1,
            state_size: 8,
            state_metadata: Vec::new(),
        };

        let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
        assert!(animator.set_float(&layout, "x", 0.5));
        assert!(animator.set_float(&layout, "y", 0.0));
        let mut pose_output = PoseOutput::new(1);
        let mut skinning = SkinningData {
            matrices: Vec::new(),
        };
        let mut root_motion = RootMotionDelta::default();

        evaluate_single_entity_with_outputs(
            &skeleton,
            &graph,
            &mut animator,
            AnimationEvalTargets {
                pose_output: &mut pose_output,
                skinning: &mut skinning,
                root_motion: Some(&mut root_motion),
                morph_weights: None,
            },
            AnimationEvalOptions {
                dt: 0.5,
                asset_server: Some(&server),
            },
            Entity::new(0, 1),
        );

        assert!((root_motion.translation.x - 2.0).abs() < 1e-5);
    }

    #[test]
    fn test_evaluate_single_entity_select_outputs_selected_root_motion_delta() {
        let skeleton = make_test_skeleton(1);
        let a_id = AssetId::new();
        let b_id = AssetId::new();
        let a = make_root_motion_clip(a_id, 2.0);
        let b = make_root_motion_clip(b_id, 10.0);
        let server = server_with_clips(&[a, b]);

        let mut layout = ParameterLayout::default();
        layout.int_names.insert("choice".into(), 0);
        let graph = CompiledAnimationGraph {
            nodes: vec![
                GraphNode::SampleClip {
                    clip_id: a_id,
                    cursor_offset: 0,
                    speed_param: None,
                    out: 0,
                },
                GraphNode::SampleClip {
                    clip_id: b_id,
                    cursor_offset: 4,
                    speed_param: None,
                    out: 1,
                },
                GraphNode::Select {
                    condition_param: 0,
                    branches: vec![0, 1],
                    out: 2,
                },
                GraphNode::Output { input: 2 },
            ],
            parameter_layout: layout.clone(),
            clip_references: vec![a_id, b_id],
            max_concurrent_poses: 3,
            state_size: 8,
            state_metadata: Vec::new(),
        };

        let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
        assert!(animator.set_int(&layout, "choice", 0));
        let mut pose_output = PoseOutput::new(1);
        let mut skinning = SkinningData {
            matrices: Vec::new(),
        };
        let mut root_motion = RootMotionDelta::default();

        evaluate_single_entity_with_outputs(
            &skeleton,
            &graph,
            &mut animator,
            AnimationEvalTargets {
                pose_output: &mut pose_output,
                skinning: &mut skinning,
                root_motion: Some(&mut root_motion),
                morph_weights: None,
            },
            AnimationEvalOptions {
                dt: 0.5,
                asset_server: Some(&server),
            },
            Entity::new(0, 1),
        );

        assert!((root_motion.translation.x - 1.0).abs() < 1e-5);
    }

    #[test]
    fn test_apply_root_motion_to_transform_mode() {
        let delta = RootMotionDelta {
            translation: Vec3::new(0.0, 0.0, 2.0),
            rotation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
        };
        let mut transform = LocalTransform3D {
            position: Vec3::new(1.0, 0.0, 0.0),
            rotation: Quat::from_rotation_y(std::f32::consts::FRAC_PI_2),
            scale: Vec3::ONE,
        };

        apply_root_motion_to_transform(RootMotionMode::Transform, &delta, &mut transform);

        assert!((transform.position.x - 3.0).abs() < 1e-5);
        assert!((transform.position.z - 0.0).abs() < 1e-5);
        let forward = transform.rotation * Vec3::Z;
        assert!((forward.x - 0.0).abs() < 1e-5);
        assert!((forward.z + 1.0).abs() < 1e-5);
    }

    #[test]
    fn test_apply_root_motion_ignores_non_transform_modes() {
        let delta = RootMotionDelta {
            translation: Vec3::new(1.0, 0.0, 0.0),
            rotation: Quat::from_rotation_y(1.0),
        };
        let mut transform = LocalTransform3D::identity();

        apply_root_motion_to_transform(RootMotionMode::None, &delta, &mut transform);

        assert_eq!(transform, LocalTransform3D::identity());
    }

    #[test]
    fn test_apply_root_motion_updates_global_transform_for_same_frame_rendering() {
        let delta = RootMotionDelta {
            translation: Vec3::new(3.0, 0.0, 0.0),
            rotation: Quat::IDENTITY,
        };
        let mut global = GlobalTransform3D {
            position: Vec3::ZERO,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        };

        apply_root_motion_to_global(RootMotionMode::Transform, &delta, &mut global);

        assert!((global.position.x - 3.0).abs() < 1e-5);
    }

    #[test]
    fn test_root_motion_propagates_descendant_globals_for_same_frame_rendering() {
        let mut world = World::new();
        world.register_component::<Animator3D>("Animator3D");
        world.register_component::<RootMotionDelta>("RootMotionDelta");
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        world.register_component::<Parent>("Parent");
        world.register_component::<SocketAttachment>("SocketAttachment");

        let parent = world.spawn();
        world.add_component(
            parent,
            LocalTransform3D {
                position: Vec3::ZERO,
                rotation: Quat::IDENTITY,
                scale: Vec3::splat(2.0),
            },
        );
        world.add_component(parent, GlobalTransform3D::identity());

        let animated = world.spawn();
        let mut animator = Animator3D::new(AssetId::NIL, 0, &ParameterLayout::default());
        animator.root_motion_mode = RootMotionMode::Transform;
        world.add_component(animated, animator);
        world.add_component(
            animated,
            RootMotionDelta {
                translation: Vec3::new(1.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
            },
        );
        world.add_component(
            animated,
            LocalTransform3D {
                position: Vec3::new(1.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.add_component(animated, GlobalTransform3D::identity());
        world.add_component(animated, Parent(parent));

        let child = world.spawn();
        world.add_component(
            child,
            LocalTransform3D {
                position: Vec3::new(0.0, 0.0, 1.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.add_component(child, GlobalTransform3D::identity());
        world.add_component(child, Parent(animated));

        let mut apply_root_motion = root_motion_apply.into_system();
        apply_root_motion.initialize(&mut world);
        apply_root_motion.run(&mut world);

        let mut propagate = animation_transform_propagate.into_system();
        propagate.initialize(&mut world);
        propagate.run(&mut world);

        let animated_global = world
            .get_component::<GlobalTransform3D>(animated)
            .expect("animated global should be propagated");
        assert!((animated_global.position.x - 4.0).abs() < 1e-5);

        let child_global = world
            .get_component::<GlobalTransform3D>(child)
            .expect("child global should be propagated");
        assert!((child_global.position.x - 4.0).abs() < 1e-5);
        assert!((child_global.position.z - 2.0).abs() < 1e-5);
    }

    #[test]
    fn test_clear_root_motion_resets_previous_delta() {
        let mut delta = RootMotionDelta {
            translation: Vec3::new(3.0, 0.0, 0.0),
            rotation: Quat::from_rotation_y(0.5),
        };
        let mut maybe_delta = Some(&mut delta);

        clear_root_motion(&mut maybe_delta);

        assert_eq!(delta.translation, Vec3::ZERO);
        assert_eq!(delta.rotation, Quat::IDENTITY);
    }

    #[test]
    fn test_update_socket_attachments_writes_bone_global_transform() {
        let mut world = World::new();
        world.register_component::<SkeletonRef>("SkeletonRef");
        world.register_component::<PoseOutput>("PoseOutput");
        world.register_component::<SocketAttachment>("SocketAttachment");
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        world.register_component::<Parent>("Parent");
        world.insert_resource(SocketAttachmentCache::default());

        let skeleton_id = AssetId::new();
        let skeleton = make_test_skeleton(2);
        let skeleton_entity = world.spawn();
        world.add_component(
            skeleton_entity,
            SkeletonRef {
                skeleton: loaded_handle(skeleton_id, skeleton.clone()),
            },
        );
        world.add_component(
            skeleton_entity,
            PoseOutput {
                local_transforms: vec![
                    BoneTransform {
                        translation: Vec3::new(1.0, 0.0, 0.0),
                        rotation: Quat::IDENTITY,
                        scale: Vec3::ONE,
                    },
                    BoneTransform {
                        translation: Vec3::new(0.0, 2.0, 0.0),
                        rotation: Quat::IDENTITY,
                        scale: Vec3::ONE,
                    },
                ],
            },
        );
        world.add_component(
            skeleton_entity,
            LocalTransform3D {
                position: Vec3::new(12.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.add_component(
            skeleton_entity,
            GlobalTransform3D {
                position: Vec3::new(10.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );

        let socket_entity = world.spawn();
        world.add_component(
            socket_entity,
            SocketAttachment {
                skeleton_entity,
                bone_index: 1,
                local_offset: BoneTransform {
                    translation: Vec3::new(0.0, 0.0, 3.0),
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                },
            },
        );
        world.add_component(socket_entity, GlobalTransform3D::identity());

        let child_entity = world.spawn();
        world.add_component(
            child_entity,
            LocalTransform3D {
                position: Vec3::new(0.0, 0.0, 4.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.add_component(child_entity, GlobalTransform3D::identity());
        world.add_component(child_entity, Parent(socket_entity));

        let mut collect_sources = collect_socket_attachment_sources.into_system();
        collect_sources.initialize(&mut world);
        collect_sources.run(&mut world);

        let mut update_sockets = update_socket_attachments.into_system();
        update_sockets.initialize(&mut world);
        update_sockets.run(&mut world);

        let mut propagate = animation_transform_propagate.into_system();
        propagate.initialize(&mut world);
        propagate.run(&mut world);

        let global = world
            .get_component::<GlobalTransform3D>(socket_entity)
            .expect("socket global transform should be written");
        assert!((global.position.x - 13.0).abs() < 1e-5);
        assert!((global.position.y - 2.0).abs() < 1e-5);
        assert!((global.position.z - 3.0).abs() < 1e-5);

        let child_global = world
            .get_component::<GlobalTransform3D>(child_entity)
            .expect("socket child global transform should be propagated");
        assert!((child_global.position.x - 13.0).abs() < 1e-5);
        assert!((child_global.position.y - 2.0).abs() < 1e-5);
        assert!((child_global.position.z - 7.0).abs() < 1e-5);
    }

    #[test]
    fn test_update_socket_attachments_resolves_chained_socket_sources() {
        let mut world = World::new();
        world.register_component::<SkeletonRef>("SkeletonRef");
        world.register_component::<PoseOutput>("PoseOutput");
        world.register_component::<SocketAttachment>("SocketAttachment");
        world.register_component::<LocalTransform3D>("LocalTransform3D");
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        world.register_component::<Parent>("Parent");
        world.insert_resource(SocketAttachmentCache::default());

        let character_skeleton = make_test_skeleton(1);
        let character = world.spawn();
        world.add_component(
            character,
            SkeletonRef {
                skeleton: loaded_handle(AssetId::new(), character_skeleton.clone()),
            },
        );
        world.add_component(
            character,
            PoseOutput {
                local_transforms: vec![BoneTransform {
                    translation: Vec3::new(1.0, 0.0, 0.0),
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                }],
            },
        );
        world.add_component(
            character,
            LocalTransform3D {
                position: Vec3::new(10.0, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                scale: Vec3::ONE,
            },
        );
        world.add_component(character, GlobalTransform3D::identity());

        let weapon_skeleton = make_test_skeleton(1);
        let weapon = world.spawn();
        world.add_component(
            weapon,
            SkeletonRef {
                skeleton: loaded_handle(AssetId::new(), weapon_skeleton.clone()),
            },
        );
        world.add_component(
            weapon,
            PoseOutput {
                local_transforms: vec![BoneTransform {
                    translation: Vec3::new(0.0, 2.0, 0.0),
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                }],
            },
        );
        world.add_component(
            weapon,
            SocketAttachment {
                skeleton_entity: character,
                bone_index: 0,
                local_offset: BoneTransform {
                    translation: Vec3::new(0.0, 0.0, 3.0),
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                },
            },
        );
        world.add_component(weapon, GlobalTransform3D::identity());

        let muzzle = world.spawn();
        world.add_component(
            muzzle,
            SocketAttachment {
                skeleton_entity: weapon,
                bone_index: 0,
                local_offset: BoneTransform {
                    translation: Vec3::new(0.0, 0.0, 4.0),
                    rotation: Quat::IDENTITY,
                    scale: Vec3::ONE,
                },
            },
        );
        world.add_component(muzzle, GlobalTransform3D::identity());

        let mut collect_sources = collect_socket_attachment_sources.into_system();
        collect_sources.initialize(&mut world);
        collect_sources.run(&mut world);

        let mut update_sockets = update_socket_attachments.into_system();
        update_sockets.initialize(&mut world);
        update_sockets.run(&mut world);

        let weapon_global = world
            .get_component::<GlobalTransform3D>(weapon)
            .expect("weapon socket global should be written");
        assert!((weapon_global.position.x - 11.0).abs() < 1e-5);
        assert!(weapon_global.position.y.abs() < 1e-5);
        assert!((weapon_global.position.z - 3.0).abs() < 1e-5);

        let muzzle_global = world
            .get_component::<GlobalTransform3D>(muzzle)
            .expect("muzzle socket global should be written");
        assert!((muzzle_global.position.x - 11.0).abs() < 1e-5);
        assert!((muzzle_global.position.y - 2.0).abs() < 1e-5);
        assert!((muzzle_global.position.z - 7.0).abs() < 1e-5);
    }

    #[test]
    fn test_evaluate_single_entity_blend_space_1d_samples_and_blends() {
        let skeleton = make_test_skeleton(1);
        let slow_id = AssetId::new();
        let fast_id = AssetId::new();
        let slow = make_translation_clip(slow_id, 0.0);
        let fast = make_translation_clip(fast_id, 10.0);
        let server = server_with_clips(&[slow, fast]);

        let mut layout = ParameterLayout::default();
        layout.float_names.insert("speed".into(), 0);
        let graph = CompiledAnimationGraph {
            nodes: vec![
                GraphNode::BlendSpace1D {
                    entries: vec![
                        crate::graph::node::BlendEntry1D {
                            position: 0.0,
                            clip_id: slow_id,
                            cursor_offset: 0,
                        },
                        crate::graph::node::BlendEntry1D {
                            position: 1.0,
                            clip_id: fast_id,
                            cursor_offset: 4,
                        },
                    ],
                    param: 0,
                    sync: None,
                    out: 0,
                },
                GraphNode::Output { input: 0 },
            ],
            parameter_layout: layout.clone(),
            clip_references: vec![slow_id, fast_id],
            max_concurrent_poses: 1,
            state_size: 8,
            state_metadata: Vec::new(),
        };

        let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
        assert!(animator.set_float(&layout, "speed", 0.5));
        let mut pose_output = PoseOutput::new(1);
        let mut skinning = SkinningData {
            matrices: Vec::new(),
        };

        evaluate_single_entity(
            &skeleton,
            &graph,
            &mut animator,
            &mut pose_output,
            &mut skinning,
            AnimationEvalOptions {
                dt: 0.5,
                asset_server: Some(&server),
            },
            Entity::new(0, 1),
        );

        assert!((pose_output.local_transforms[0].translation.x - 2.5).abs() < 1e-5);
        assert!(
            (f32::from_le_bytes(animator.graph_instance.state[0..4].try_into().unwrap()) - 0.5)
                .abs()
                < 1e-6
        );
        assert!(
            (f32::from_le_bytes(animator.graph_instance.state[4..8].try_into().unwrap()) - 0.5)
                .abs()
                < 1e-6
        );
    }

    #[test]
    fn test_evaluate_single_entity_blend_space_1d_exact_match_samples_one_entry() {
        let skeleton = make_test_skeleton(1);
        let slow_id = AssetId::new();
        let mid_id = AssetId::new();
        let fast_id = AssetId::new();
        let slow = make_translation_clip(slow_id, 0.0);
        let mid = make_translation_clip(mid_id, 10.0);
        let fast = make_translation_clip(fast_id, 20.0);
        let server = server_with_clips(&[slow, mid, fast]);

        let mut layout = ParameterLayout::default();
        layout.float_names.insert("speed".into(), 0);
        let graph = CompiledAnimationGraph {
            nodes: vec![
                GraphNode::BlendSpace1D {
                    entries: vec![
                        crate::graph::node::BlendEntry1D {
                            position: 0.0,
                            clip_id: slow_id,
                            cursor_offset: 0,
                        },
                        crate::graph::node::BlendEntry1D {
                            position: 1.0,
                            clip_id: mid_id,
                            cursor_offset: 4,
                        },
                        crate::graph::node::BlendEntry1D {
                            position: 2.0,
                            clip_id: fast_id,
                            cursor_offset: 8,
                        },
                    ],
                    param: 0,
                    sync: None,
                    out: 0,
                },
                GraphNode::Output { input: 0 },
            ],
            parameter_layout: layout.clone(),
            clip_references: vec![slow_id, mid_id, fast_id],
            max_concurrent_poses: 1,
            state_size: 12,
            state_metadata: Vec::new(),
        };

        let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
        assert!(animator.set_float(&layout, "speed", 1.0));
        let mut pose_output = PoseOutput::new(1);
        let mut skinning = SkinningData {
            matrices: Vec::new(),
        };

        evaluate_single_entity(
            &skeleton,
            &graph,
            &mut animator,
            &mut pose_output,
            &mut skinning,
            AnimationEvalOptions {
                dt: 0.5,
                asset_server: Some(&server),
            },
            Entity::new(0, 1),
        );

        assert!((pose_output.local_transforms[0].translation.x - 5.0).abs() < 1e-5);
        assert_eq!(
            f32::from_le_bytes(animator.graph_instance.state[0..4].try_into().unwrap()),
            0.0
        );
        assert!(
            (f32::from_le_bytes(animator.graph_instance.state[4..8].try_into().unwrap()) - 0.5)
                .abs()
                < 1e-6
        );
        assert_eq!(
            f32::from_le_bytes(animator.graph_instance.state[8..12].try_into().unwrap()),
            0.0
        );
    }

    #[test]
    fn test_evaluate_single_entity_blend_space_2d_samples_and_blends() {
        let skeleton = make_test_skeleton(1);
        let left_id = AssetId::new();
        let right_id = AssetId::new();
        let left = make_translation_clip(left_id, 0.0);
        let right = make_translation_clip(right_id, 10.0);
        let server = server_with_clips(&[left, right]);

        let mut layout = ParameterLayout::default();
        layout.float_names.insert("x".into(), 0);
        layout.float_names.insert("y".into(), 1);
        let graph = CompiledAnimationGraph {
            nodes: vec![
                GraphNode::BlendSpace2D {
                    entries: vec![
                        crate::graph::node::BlendEntry2D {
                            position: [0.0, 0.0],
                            clip_id: left_id,
                            cursor_offset: 0,
                        },
                        crate::graph::node::BlendEntry2D {
                            position: [1.0, 0.0],
                            clip_id: right_id,
                            cursor_offset: 4,
                        },
                    ],
                    param_x: 0,
                    param_y: 1,
                    sync: None,
                    out: 0,
                },
                GraphNode::Output { input: 0 },
            ],
            parameter_layout: layout.clone(),
            clip_references: vec![left_id, right_id],
            max_concurrent_poses: 1,
            state_size: 8,
            state_metadata: Vec::new(),
        };

        let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
        assert!(animator.set_float(&layout, "x", 0.5));
        assert!(animator.set_float(&layout, "y", 0.0));
        let mut pose_output = PoseOutput::new(1);
        let mut skinning = SkinningData {
            matrices: Vec::new(),
        };

        evaluate_single_entity(
            &skeleton,
            &graph,
            &mut animator,
            &mut pose_output,
            &mut skinning,
            AnimationEvalOptions {
                dt: 0.5,
                asset_server: Some(&server),
            },
            Entity::new(0, 1),
        );

        assert!((pose_output.local_transforms[0].translation.x - 2.5).abs() < 1e-5);
        assert!(
            (f32::from_le_bytes(animator.graph_instance.state[0..4].try_into().unwrap()) - 0.5)
                .abs()
                < 1e-6
        );
        assert!(
            (f32::from_le_bytes(animator.graph_instance.state[4..8].try_into().unwrap()) - 0.5)
                .abs()
                < 1e-6
        );
    }

    #[test]
    fn test_evaluate_single_entity_blend_space_2d_missing_clip_advances_cursor_and_uses_rest_pose()
    {
        let skeleton = make_test_skeleton(1);
        let missing_id = AssetId::new();
        let loaded_id = AssetId::new();
        let loaded = make_translation_clip(loaded_id, 10.0);
        let server = server_with_clips(&[loaded]);

        let mut layout = ParameterLayout::default();
        layout.float_names.insert("x".into(), 0);
        layout.float_names.insert("y".into(), 1);
        let graph = CompiledAnimationGraph {
            nodes: vec![
                GraphNode::BlendSpace2D {
                    entries: vec![
                        crate::graph::node::BlendEntry2D {
                            position: [0.0, 0.0],
                            clip_id: missing_id,
                            cursor_offset: 0,
                        },
                        crate::graph::node::BlendEntry2D {
                            position: [1.0, 0.0],
                            clip_id: loaded_id,
                            cursor_offset: 4,
                        },
                    ],
                    param_x: 0,
                    param_y: 1,
                    sync: None,
                    out: 0,
                },
                GraphNode::Output { input: 0 },
            ],
            parameter_layout: layout.clone(),
            clip_references: vec![missing_id, loaded_id],
            max_concurrent_poses: 1,
            state_size: 8,
            state_metadata: Vec::new(),
        };

        let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
        assert!(animator.set_float(&layout, "x", 0.5));
        assert!(animator.set_float(&layout, "y", 0.0));
        let mut pose_output = PoseOutput::new(1);
        let mut skinning = SkinningData {
            matrices: Vec::new(),
        };

        evaluate_single_entity(
            &skeleton,
            &graph,
            &mut animator,
            &mut pose_output,
            &mut skinning,
            AnimationEvalOptions {
                dt: 0.5,
                asset_server: Some(&server),
            },
            Entity::new(0, 1),
        );

        assert!((pose_output.local_transforms[0].translation.x - 2.5).abs() < 1e-5);
        assert!(
            (f32::from_le_bytes(animator.graph_instance.state[0..4].try_into().unwrap()) - 0.5)
                .abs()
                < 1e-6
        );
        assert!(
            (f32::from_le_bytes(animator.graph_instance.state[4..8].try_into().unwrap()) - 0.5)
                .abs()
                < 1e-6
        );
    }

    #[test]
    fn test_evaluate_single_entity_blend_space_2d_exact_match_samples_one_entry() {
        let skeleton = make_test_skeleton(1);
        let left_id = AssetId::new();
        let right_id = AssetId::new();
        let left = make_translation_clip(left_id, 0.0);
        let right = make_translation_clip(right_id, 10.0);
        let server = server_with_clips(&[left, right]);

        let mut layout = ParameterLayout::default();
        layout.float_names.insert("x".into(), 0);
        layout.float_names.insert("y".into(), 1);
        let graph = CompiledAnimationGraph {
            nodes: vec![
                GraphNode::BlendSpace2D {
                    entries: vec![
                        crate::graph::node::BlendEntry2D {
                            position: [0.0, 0.0],
                            clip_id: left_id,
                            cursor_offset: 0,
                        },
                        crate::graph::node::BlendEntry2D {
                            position: [1.0, 0.0],
                            clip_id: right_id,
                            cursor_offset: 4,
                        },
                    ],
                    param_x: 0,
                    param_y: 1,
                    sync: None,
                    out: 0,
                },
                GraphNode::Output { input: 0 },
            ],
            parameter_layout: layout.clone(),
            clip_references: vec![left_id, right_id],
            max_concurrent_poses: 1,
            state_size: 8,
            state_metadata: Vec::new(),
        };

        let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
        assert!(animator.set_float(&layout, "x", 1.0));
        assert!(animator.set_float(&layout, "y", 0.0));
        let mut pose_output = PoseOutput::new(1);
        let mut skinning = SkinningData {
            matrices: Vec::new(),
        };

        evaluate_single_entity(
            &skeleton,
            &graph,
            &mut animator,
            &mut pose_output,
            &mut skinning,
            AnimationEvalOptions {
                dt: 0.5,
                asset_server: Some(&server),
            },
            Entity::new(0, 1),
        );

        assert!((pose_output.local_transforms[0].translation.x - 5.0).abs() < 1e-5);
        assert_eq!(
            f32::from_le_bytes(animator.graph_instance.state[0..4].try_into().unwrap()),
            0.0
        );
        assert!(
            (f32::from_le_bytes(animator.graph_instance.state[4..8].try_into().unwrap()) - 0.5)
                .abs()
                < 1e-6
        );
    }

    #[test]
    fn test_evaluate_single_entity_blend_space_2d_weights_three_entries() {
        let skeleton = make_test_skeleton(1);
        let a_id = AssetId::new();
        let b_id = AssetId::new();
        let c_id = AssetId::new();
        let a = make_translation_clip(a_id, 0.0);
        let b = make_translation_clip(b_id, 10.0);
        let c = make_translation_clip(c_id, 20.0);
        let server = server_with_clips(&[a, b, c]);

        let mut layout = ParameterLayout::default();
        layout.float_names.insert("x".into(), 0);
        layout.float_names.insert("y".into(), 1);
        let graph = CompiledAnimationGraph {
            nodes: vec![
                GraphNode::BlendSpace2D {
                    entries: vec![
                        crate::graph::node::BlendEntry2D {
                            position: [-1.0, 0.0],
                            clip_id: a_id,
                            cursor_offset: 0,
                        },
                        crate::graph::node::BlendEntry2D {
                            position: [1.0, 0.0],
                            clip_id: b_id,
                            cursor_offset: 4,
                        },
                        crate::graph::node::BlendEntry2D {
                            position: [0.0, 1.0],
                            clip_id: c_id,
                            cursor_offset: 8,
                        },
                    ],
                    param_x: 0,
                    param_y: 1,
                    sync: None,
                    out: 0,
                },
                GraphNode::Output { input: 0 },
            ],
            parameter_layout: layout.clone(),
            clip_references: vec![a_id, b_id, c_id],
            max_concurrent_poses: 1,
            state_size: 12,
            state_metadata: Vec::new(),
        };

        let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
        assert!(animator.set_float(&layout, "x", 0.0));
        assert!(animator.set_float(&layout, "y", 0.0));
        let mut pose_output = PoseOutput::new(1);
        let mut skinning = SkinningData {
            matrices: Vec::new(),
        };

        evaluate_single_entity(
            &skeleton,
            &graph,
            &mut animator,
            &mut pose_output,
            &mut skinning,
            AnimationEvalOptions {
                dt: 0.5,
                asset_server: Some(&server),
            },
            Entity::new(0, 1),
        );

        assert!((pose_output.local_transforms[0].translation.x - 5.0).abs() < 1e-5);
    }

    #[test]
    fn test_evaluate_single_entity_blend_space_2d_far_parameters_still_normalize_weights() {
        let skeleton = make_test_skeleton(1);
        let left_id = AssetId::new();
        let right_id = AssetId::new();
        let left = make_translation_clip(left_id, 0.0);
        let right = make_translation_clip(right_id, 10.0);
        let server = server_with_clips(&[left, right]);

        let mut layout = ParameterLayout::default();
        layout.float_names.insert("x".into(), 0);
        layout.float_names.insert("y".into(), 1);
        let graph = CompiledAnimationGraph {
            nodes: vec![
                GraphNode::BlendSpace2D {
                    entries: vec![
                        crate::graph::node::BlendEntry2D {
                            position: [0.0, 0.0],
                            clip_id: left_id,
                            cursor_offset: 0,
                        },
                        crate::graph::node::BlendEntry2D {
                            position: [1.0, 0.0],
                            clip_id: right_id,
                            cursor_offset: 4,
                        },
                    ],
                    param_x: 0,
                    param_y: 1,
                    sync: None,
                    out: 0,
                },
                GraphNode::Output { input: 0 },
            ],
            parameter_layout: layout.clone(),
            clip_references: vec![left_id, right_id],
            max_concurrent_poses: 1,
            state_size: 8,
            state_metadata: Vec::new(),
        };

        let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
        assert!(animator.set_float(&layout, "x", 10_000.0));
        assert!(animator.set_float(&layout, "y", 0.0));
        let mut pose_output = PoseOutput::new(1);
        let mut skinning = SkinningData {
            matrices: Vec::new(),
        };

        evaluate_single_entity(
            &skeleton,
            &graph,
            &mut animator,
            &mut pose_output,
            &mut skinning,
            AnimationEvalOptions {
                dt: 0.5,
                asset_server: Some(&server),
            },
            Entity::new(0, 1),
        );

        let left_weight = 1.0 / (10_000.0_f32 * 10_000.0);
        let right_distance = 9_999.0_f32;
        let right_weight = 1.0 / (right_distance * right_distance);
        let expected = 5.0 * right_weight / (left_weight + right_weight);
        assert!((pose_output.local_transforms[0].translation.x - expected).abs() < 1e-5);
    }

    #[test]
    fn test_evaluate_single_entity_blend_space_1d_missing_clip_advances_cursor_and_uses_rest_pose()
    {
        let skeleton = make_test_skeleton(1);
        let missing_id = AssetId::new();
        let loaded_id = AssetId::new();
        let loaded = make_translation_clip(loaded_id, 10.0);
        let server = server_with_clips(&[loaded]);

        let mut layout = ParameterLayout::default();
        layout.float_names.insert("speed".into(), 0);
        let graph = CompiledAnimationGraph {
            nodes: vec![
                GraphNode::BlendSpace1D {
                    entries: vec![
                        crate::graph::node::BlendEntry1D {
                            position: 0.0,
                            clip_id: missing_id,
                            cursor_offset: 0,
                        },
                        crate::graph::node::BlendEntry1D {
                            position: 1.0,
                            clip_id: loaded_id,
                            cursor_offset: 4,
                        },
                    ],
                    param: 0,
                    sync: None,
                    out: 0,
                },
                GraphNode::Output { input: 0 },
            ],
            parameter_layout: layout.clone(),
            clip_references: vec![missing_id, loaded_id],
            max_concurrent_poses: 1,
            state_size: 8,
            state_metadata: Vec::new(),
        };

        let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
        assert!(animator.set_float(&layout, "speed", 0.5));
        let mut pose_output = PoseOutput::new(1);
        let mut skinning = SkinningData {
            matrices: Vec::new(),
        };

        evaluate_single_entity(
            &skeleton,
            &graph,
            &mut animator,
            &mut pose_output,
            &mut skinning,
            AnimationEvalOptions {
                dt: 0.5,
                asset_server: Some(&server),
            },
            Entity::new(0, 1),
        );

        assert!((pose_output.local_transforms[0].translation.x - 2.5).abs() < 1e-5);
        assert!(
            (f32::from_le_bytes(animator.graph_instance.state[0..4].try_into().unwrap()) - 0.5)
                .abs()
                < 1e-6
        );
        assert!(
            (f32::from_le_bytes(animator.graph_instance.state[4..8].try_into().unwrap()) - 0.5)
                .abs()
                < 1e-6
        );
    }

    #[test]
    fn test_evaluate_single_entity_blend_space_1d_sync_samples_and_advances_cursors() {
        let skeleton = make_test_skeleton(1);
        let slow_id = AssetId::new();
        let fast_id = AssetId::new();
        let slow = make_translation_clip(slow_id, 0.0);
        let fast = make_translation_clip(fast_id, 10.0);
        let server = server_with_clips(&[slow, fast]);

        let mut layout = ParameterLayout::default();
        layout.float_names.insert("speed".into(), 0);
        let graph = CompiledAnimationGraph {
            nodes: vec![
                GraphNode::BlendSpace1D {
                    entries: vec![
                        crate::graph::node::BlendEntry1D {
                            position: 0.0,
                            clip_id: slow_id,
                            cursor_offset: 0,
                        },
                        crate::graph::node::BlendEntry1D {
                            position: 1.0,
                            clip_id: fast_id,
                            cursor_offset: 4,
                        },
                    ],
                    param: 0,
                    sync: Some(SyncGroupConfig {
                        group_name: "locomotion".into(),
                        marker_based: false,
                    }),
                    out: 0,
                },
                GraphNode::Output { input: 0 },
            ],
            parameter_layout: layout.clone(),
            clip_references: vec![slow_id, fast_id],
            max_concurrent_poses: 1,
            state_size: 8,
            state_metadata: Vec::new(),
        };

        let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
        assert!(animator.set_float(&layout, "speed", 0.5));
        let mut pose_output = PoseOutput::new(1);
        let mut skinning = SkinningData {
            matrices: Vec::new(),
        };

        evaluate_single_entity(
            &skeleton,
            &graph,
            &mut animator,
            &mut pose_output,
            &mut skinning,
            AnimationEvalOptions {
                dt: 0.5,
                asset_server: Some(&server),
            },
            Entity::new(0, 1),
        );

        assert!(
            (pose_output.local_transforms[0].translation.x - 2.5).abs() < 1e-5,
            "expected synced blend pose to sample both clips"
        );
        assert!(
            (f32::from_le_bytes(animator.graph_instance.state[0..4].try_into().unwrap()) - 0.5)
                .abs()
                < 1e-6
        );
        assert!(
            (f32::from_le_bytes(animator.graph_instance.state[4..8].try_into().unwrap()) - 0.5)
                .abs()
                < 1e-6
        );
    }

    #[test]
    fn test_evaluate_single_entity_blend_space_2d_sync_samples_and_advances_cursors() {
        let skeleton = make_test_skeleton(1);
        let left_id = AssetId::new();
        let right_id = AssetId::new();
        let left = make_translation_clip(left_id, 0.0);
        let right = make_translation_clip(right_id, 10.0);
        let server = server_with_clips(&[left, right]);

        let mut layout = ParameterLayout::default();
        layout.float_names.insert("x".into(), 0);
        layout.float_names.insert("y".into(), 1);
        let graph = CompiledAnimationGraph {
            nodes: vec![
                GraphNode::BlendSpace2D {
                    entries: vec![
                        crate::graph::node::BlendEntry2D {
                            position: [0.0, 0.0],
                            clip_id: left_id,
                            cursor_offset: 0,
                        },
                        crate::graph::node::BlendEntry2D {
                            position: [1.0, 0.0],
                            clip_id: right_id,
                            cursor_offset: 4,
                        },
                    ],
                    param_x: 0,
                    param_y: 1,
                    sync: Some(SyncGroupConfig {
                        group_name: "locomotion".into(),
                        marker_based: true,
                    }),
                    out: 0,
                },
                GraphNode::Output { input: 0 },
            ],
            parameter_layout: layout.clone(),
            clip_references: vec![left_id, right_id],
            max_concurrent_poses: 1,
            state_size: 8,
            state_metadata: Vec::new(),
        };

        let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &layout);
        assert!(animator.set_float(&layout, "x", 0.5));
        assert!(animator.set_float(&layout, "y", 0.0));
        let mut pose_output = PoseOutput::new(1);
        let mut skinning = SkinningData {
            matrices: Vec::new(),
        };

        evaluate_single_entity(
            &skeleton,
            &graph,
            &mut animator,
            &mut pose_output,
            &mut skinning,
            AnimationEvalOptions {
                dt: 0.5,
                asset_server: Some(&server),
            },
            Entity::new(0, 1),
        );

        assert!(
            (pose_output.local_transforms[0].translation.x - 2.5).abs() < 1e-5,
            "expected synced blend pose to sample both clips"
        );
        assert!(
            (f32::from_le_bytes(animator.graph_instance.state[0..4].try_into().unwrap()) - 0.5)
                .abs()
                < 1e-6
        );
        assert!(
            (f32::from_le_bytes(animator.graph_instance.state[4..8].try_into().unwrap()) - 0.5)
                .abs()
                < 1e-6
        );
    }

    #[test]
    fn test_evaluate_single_entity_autoloads_catalog_clip() {
        let skeleton = make_test_skeleton(2);
        let clip_id = AssetId::new();
        let clip = make_translation_clip(clip_id, 8.0);
        let graph = CompiledAnimationGraph {
            nodes: vec![
                GraphNode::SampleClip {
                    clip_id,
                    cursor_offset: 0,
                    speed_param: None,
                    out: 0,
                },
                GraphNode::Output { input: 0 },
            ],
            parameter_layout: ParameterLayout::default(),
            clip_references: vec![clip_id],
            max_concurrent_poses: 1,
            state_size: 4,
            state_metadata: Vec::new(),
        };
        let catalog = TomlCatalog::from_toml(&format!(
            r#"
[[groups]]
id = 1
file = "animations.bin"
compression = "none"

[[entries]]
asset_id = "{clip_id}"
type_name = "AnimationClip3D"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["clips/walk.acaciadata"]
"#
        ))
        .unwrap();
        let mut provider = MemoryProvider::new();
        provider.insert(clip_id, bincode::serialize(&clip).expect("serialize clip"));
        let mut server = AssetServer::new();
        server.register_loader(AnimationClip3DLoader);
        server.add_catalog(catalog);
        server.add_provider(provider);

        let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, &graph.parameter_layout);
        let mut pose_output = PoseOutput::new(2);
        let mut skinning = SkinningData {
            matrices: Vec::new(),
        };
        let entity = Entity::new(0, 1);

        evaluate_single_entity(
            &skeleton,
            &graph,
            &mut animator,
            &mut pose_output,
            &mut skinning,
            AnimationEvalOptions {
                dt: 0.5,
                asset_server: Some(&server),
            },
            entity,
        );
        assert_eq!(pose_output.local_transforms, skeleton.rest_pose);

        let handle = server
            .get_handle::<AnimationClip3D>(clip_id)
            .expect("catalog clip should create an AssetServer handle");
        let start = std::time::Instant::now();
        while handle.state() != HandleState::Loaded {
            if handle.state() == HandleState::Failed {
                panic!("catalog clip load failed: {:?}", handle.error().as_deref());
            }
            assert!(
                start.elapsed() <= std::time::Duration::from_secs(5),
                "catalog clip load timed out"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        evaluate_single_entity(
            &skeleton,
            &graph,
            &mut animator,
            &mut pose_output,
            &mut skinning,
            AnimationEvalOptions {
                dt: 0.5,
                asset_server: Some(&server),
            },
            entity,
        );

        assert!((pose_output.local_transforms[0].translation.x - 8.0).abs() < 1e-5);
        assert_eq!(pose_output.local_transforms[1], skeleton.rest_pose[1]);
    }

    #[test]
    fn test_evaluate_single_entity_skinning_matrices() {
        let skeleton = make_test_skeleton(2);
        let graph = make_simple_graph();
        let layout = &graph.parameter_layout;

        let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, layout);
        let mut pose_output = PoseOutput::new(2);
        let mut skinning = SkinningData {
            matrices: Vec::new(),
        };
        let entity = Entity::new(1, 1);

        evaluate_single_entity(
            &skeleton,
            &graph,
            &mut animator,
            &mut pose_output,
            &mut skinning,
            AnimationEvalOptions {
                dt: 1.0 / 60.0,
                asset_server: None,
            },
            entity,
        );

        // With identity inverse bind matrices, skinning matrices should equal
        // the model-space transforms computed from the local pose chain.
        assert_eq!(skinning.matrices.len(), 2);

        // Root bone: model-space == local-space.
        let root_expected = pose_output.local_transforms[0].to_mat4();
        let root_diff = (skinning.matrices[0] - root_expected).abs_diff_eq(Mat4::ZERO, 1e-5);
        assert!(root_diff, "root skinning matrix mismatch");

        // Child bone: model-space == parent * local.
        let child_expected =
            pose_output.local_transforms[0].to_mat4() * pose_output.local_transforms[1].to_mat4();
        let child_diff = (skinning.matrices[1] - child_expected).abs_diff_eq(Mat4::ZERO, 1e-5);
        assert!(child_diff, "child skinning matrix mismatch");
    }

    #[test]
    fn test_evaluate_single_entity_resets_triggers() {
        let skeleton = make_test_skeleton(1);
        let graph = make_simple_graph();

        let mut layout = ParameterLayout::default();
        layout.trigger_names.insert("jump".into(), 0);

        let graph_with_trigger = CompiledAnimationGraph {
            parameter_layout: layout.clone(),
            ..graph
        };

        let mut animator = Animator3D::new(AssetId::NIL, graph_with_trigger.state_size, &layout);
        animator.set_trigger(&layout, "jump");
        assert!(animator.parameters.trigger(0));

        let mut pose_output = PoseOutput::new(1);
        let mut skinning = SkinningData {
            matrices: Vec::new(),
        };
        let entity = Entity::new(0, 1);

        evaluate_single_entity(
            &skeleton,
            &graph_with_trigger,
            &mut animator,
            &mut pose_output,
            &mut skinning,
            AnimationEvalOptions {
                dt: 1.0 / 60.0,
                asset_server: None,
            },
            entity,
        );

        // Triggers should be reset after evaluation.
        assert!(
            !animator.parameters.trigger(0),
            "trigger should be reset after evaluation"
        );
    }

    #[test]
    fn test_evaluate_single_entity_disabled_speed() {
        let skeleton = make_test_skeleton(1);
        let graph = make_simple_graph();
        let layout = &graph.parameter_layout;

        let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, layout);
        animator.speed = 2.0;

        let mut pose_output = PoseOutput::new(1);
        let mut skinning = SkinningData {
            matrices: Vec::new(),
        };
        let entity = Entity::new(0, 1);

        // First evaluation at speed 2.0.
        evaluate_single_entity(
            &skeleton,
            &graph,
            &mut animator,
            &mut pose_output,
            &mut skinning,
            AnimationEvalOptions {
                dt: 1.0 / 60.0,
                asset_server: None,
            },
            entity,
        );

        // The cursor should have advanced by dt * speed (2.0 * 1/60).
        // The cursor is stored as an f32 at offset 0 in the graph instance state.
        let cursor_bytes: [u8; 4] = animator.graph_instance.state[0..4].try_into().unwrap();
        let cursor = f32::from_le_bytes(cursor_bytes);
        let expected = (1.0 / 60.0) * 2.0;
        assert!(
            (cursor - expected).abs() < 1e-6,
            "cursor should advance by dt*speed, got {cursor}, expected {expected}"
        );
    }

    #[test]
    fn test_evaluate_single_entity_no_output_node() {
        let skeleton = make_test_skeleton(2);

        // Graph with no Output node.
        let graph = CompiledAnimationGraph {
            nodes: vec![GraphNode::SampleClip {
                clip_id: AssetId::NIL,
                cursor_offset: 0,
                speed_param: None,
                out: 0,
            }],
            parameter_layout: ParameterLayout::default(),
            clip_references: vec![],
            max_concurrent_poses: 4,
            state_size: 4,
            state_metadata: Vec::new(),
        };
        let layout = &graph.parameter_layout;

        let mut animator = Animator3D::new(AssetId::NIL, graph.state_size, layout);
        let mut pose_output = PoseOutput::new(2);
        let mut skinning = SkinningData {
            matrices: Vec::new(),
        };
        let entity = Entity::new(0, 1);

        evaluate_single_entity(
            &skeleton,
            &graph,
            &mut animator,
            &mut pose_output,
            &mut skinning,
            AnimationEvalOptions {
                dt: 1.0 / 60.0,
                asset_server: None,
            },
            entity,
        );

        // With no output node, should fall back to rest pose.
        for (i, bt) in pose_output.local_transforms.iter().enumerate() {
            assert_eq!(
                *bt, skeleton.rest_pose[i],
                "bone {i} should fall back to rest pose when no Output node"
            );
        }
        assert_eq!(skinning.matrices.len(), 2);
    }

    #[test]
    fn test_animation_evaluate_resolves_loaded_graph_from_asset_server() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugin(AnimationPlugin);

        let graph_id = AssetId::new();
        let graph = make_simple_graph();
        {
            let server = app.world.resource_mut::<AssetServer>();
            server.register_loader(TestGraphLoader {
                graph: graph.clone(),
            });
            add_test_graph_catalog(server, graph_id);
            let handle = server.load_from_bytes::<CompiledAnimationGraph>(graph_id, b"graph");
            assert_eq!(handle.state(), HandleState::Loaded);
        }

        let skeleton = make_test_skeleton(3);
        let skeleton_id = AssetId::new();
        let skeleton_handle = loaded_handle(skeleton_id, skeleton.clone());
        let entity = app.world.spawn();
        app.world.insert(
            entity,
            SkeletonRef {
                skeleton: skeleton_handle,
            },
        );
        app.world.insert(
            entity,
            Animator3D::new(graph_id, 0, &ParameterLayout::default()),
        );
        app.world.insert(entity, PoseOutput::new(3));
        app.world.insert(
            entity,
            SkinningData {
                matrices: Vec::new(),
            },
        );

        app.run_once();

        let animator = app.world.get::<Animator3D>(entity).unwrap();
        assert_eq!(animator.graph_instance.graph_id(), graph_id);
        assert_eq!(
            animator.graph_instance.state.len(),
            graph.state_size as usize
        );
        assert_eq!(animator.parameter_layout, graph.parameter_layout);

        let pose_output = app.world.get::<PoseOutput>(entity).unwrap();
        assert_eq!(pose_output.local_transforms, skeleton.rest_pose);

        let skinning = app.world.get::<SkinningData>(entity).unwrap();
        assert_eq!(skinning.matrices.len(), 3);
    }

    #[test]
    fn test_animation_evaluate_samples_loaded_clip_asset() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugin(AnimationPlugin);

        let graph_id = AssetId::new();
        let clip_id = AssetId::new();
        let clip = make_translation_clip(clip_id, 4.0);
        let graph = CompiledAnimationGraph {
            nodes: vec![
                GraphNode::SampleClip {
                    clip_id,
                    cursor_offset: 0,
                    speed_param: None,
                    out: 0,
                },
                GraphNode::Output { input: 0 },
            ],
            parameter_layout: ParameterLayout::default(),
            clip_references: vec![clip_id],
            max_concurrent_poses: 1,
            state_size: 4,
            state_metadata: Vec::new(),
        };
        {
            let server = app.world.resource_mut::<AssetServer>();
            server.register_loader(TestGraphLoader {
                graph: graph.clone(),
            });
            add_test_graph_catalog(server, graph_id);
            let graph_handle = server.load_from_bytes::<CompiledAnimationGraph>(graph_id, b"graph");
            assert_eq!(graph_handle.state(), HandleState::Loaded);
            let clip_bytes = bincode::serialize(&clip).expect("serialize clip");
            let clip_handle = server.load_from_bytes::<AnimationClip3D>(clip_id, &clip_bytes);
            assert_eq!(clip_handle.state(), HandleState::Loaded);
        }

        let skeleton = make_test_skeleton(2);
        let skeleton_handle = loaded_handle(AssetId::new(), skeleton.clone());
        let entity = app.world.spawn();
        app.world.insert(
            entity,
            SkeletonRef {
                skeleton: skeleton_handle,
            },
        );
        app.world.insert(
            entity,
            Animator3D::new(graph_id, graph.state_size, &graph.parameter_layout),
        );
        app.world.insert(entity, PoseOutput::new(2));
        app.world.insert(
            entity,
            SkinningData {
                matrices: Vec::new(),
            },
        );

        app.run_once();

        let pose_output = app.world.get::<PoseOutput>(entity).unwrap();
        assert!(pose_output.local_transforms[0].translation.x > 0.0);
        assert_eq!(pose_output.local_transforms[1], skeleton.rest_pose[1]);
    }

    #[test]
    fn test_animation_evaluate_autoloads_catalog_graph() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugin(AnimationPlugin);

        let graph_id = AssetId::new();
        let graph = make_simple_graph();
        let catalog = TomlCatalog::from_toml(&format!(
            r#"
[[groups]]
id = 1
file = "animations.bin"
compression = "none"

[[entries]]
asset_id = "{graph_id}"
type_name = "CompiledAnimationGraph"
content_group = 1
offset = 0
compressed_size = 5
uncompressed_size = 5
keys = ["graphs/simple.acag-test"]
"#
        ))
        .unwrap();
        let mut provider = MemoryProvider::new();
        provider.insert(graph_id, b"graph".to_vec());
        {
            let server = app.world.resource_mut::<AssetServer>();
            server.register_loader(TestGraphLoader {
                graph: graph.clone(),
            });
            server.add_catalog(catalog);
            server.add_provider(provider);
        }

        let skeleton = make_test_skeleton(2);
        let skeleton_handle = loaded_handle(AssetId::new(), skeleton.clone());
        let entity = app.world.spawn();
        app.world.insert(
            entity,
            SkeletonRef {
                skeleton: skeleton_handle,
            },
        );
        app.world.insert(
            entity,
            Animator3D::new(graph_id, 0, &ParameterLayout::default()),
        );
        app.world.insert(entity, PoseOutput::new(2));
        app.world.insert(
            entity,
            SkinningData {
                matrices: Vec::new(),
            },
        );

        app.run_once();

        let handle = {
            let server = app.world.resource::<AssetServer>();
            server
                .get_handle::<CompiledAnimationGraph>(graph_id)
                .expect("catalog graph should create an AssetServer handle")
        };
        let start = std::time::Instant::now();
        while handle.state() != HandleState::Loaded {
            if handle.state() == HandleState::Failed {
                panic!("catalog graph load failed: {:?}", handle.error().as_deref());
            }
            assert!(
                start.elapsed() <= std::time::Duration::from_secs(5),
                "catalog graph load timed out"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }

        app.update();

        let animator = app.world.get::<Animator3D>(entity).unwrap();
        assert_eq!(animator.graph_instance.graph_id(), graph_id);
        assert_eq!(
            animator.graph_instance.state.len(),
            graph.state_size as usize
        );

        let pose_output = app.world.get::<PoseOutput>(entity).unwrap();
        assert_eq!(pose_output.local_transforms, skeleton.rest_pose);
    }

    #[test]
    fn test_animation_evaluate_uses_loaded_graph_handle_without_server_lookup() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugin(AnimationPlugin);

        let graph_id = AssetId::new();
        let graph = make_simple_graph();
        let graph_handle = loaded_handle(graph_id, graph.clone());
        let skeleton = make_test_skeleton(2);
        let skeleton_handle = loaded_handle(AssetId::new(), skeleton.clone());
        let entity = app.world.spawn();
        app.world.insert(
            entity,
            SkeletonRef {
                skeleton: skeleton_handle,
            },
        );
        app.world
            .insert(entity, Animator3D::from_graph_handle(graph_handle));
        app.world.insert(entity, PoseOutput::new(2));
        app.world.insert(
            entity,
            SkinningData {
                matrices: Vec::new(),
            },
        );

        app.run_once();

        let animator = app.world.get::<Animator3D>(entity).unwrap();
        assert_eq!(
            animator.graph_instance.state.len(),
            graph.state_size as usize
        );

        let pose_output = app.world.get::<PoseOutput>(entity).unwrap();
        assert_eq!(pose_output.local_transforms, skeleton.rest_pose);
    }

    #[test]
    fn test_animation_evaluate_missing_graph_falls_back_without_failed_handle() {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        app.add_plugin(AnimationPlugin);

        let graph_id = AssetId::new();
        let skeleton = make_test_skeleton(2);
        let skeleton_handle = loaded_handle(AssetId::new(), skeleton.clone());
        let entity = app.world.spawn();
        app.world.insert(
            entity,
            SkeletonRef {
                skeleton: skeleton_handle,
            },
        );
        app.world.insert(
            entity,
            Animator3D::new(graph_id, 0, &ParameterLayout::default()),
        );
        app.world.insert(entity, PoseOutput::new(2));
        app.world.insert(
            entity,
            SkinningData {
                matrices: Vec::new(),
            },
        );

        app.run_once();

        let pose_output = app.world.get::<PoseOutput>(entity).unwrap();
        assert_eq!(pose_output.local_transforms, skeleton.rest_pose);

        let server = app.world.resource::<AssetServer>();
        assert!(server
            .get_handle::<CompiledAnimationGraph>(graph_id)
            .is_none());
    }
}
