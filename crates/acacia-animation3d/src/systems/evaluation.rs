#[cfg(any(test, feature = "runtime-render"))]
use std::collections::HashMap;
use std::collections::HashSet;
use std::ops::DerefMut;
use std::sync::Arc;
#[cfg(feature = "runtime-render")]
use std::sync::Weak;

use acacia_core::{AssetId, AssetState, Entity};
use acacia_ecs::MutRef;
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::system::param::EventWriter;
#[cfg(feature = "runtime-render")]
use acacia_ecs::system::param::{Res, ResMut};
use acacia_ecs::transform3d::{Transform3D, WorldTransform3D};
#[cfg(feature = "runtime-render")]
use acacia_gpu::{BufferStore, FrameUploadBatch, GpuDevice};
use acacia_loader::AssetServer;
#[cfg(feature = "runtime-render")]
use acacia_render3d::{
    MeshFilter, MeshVertexOverrideStore, MorphTargetSet, MorphWeight, SkinnedMeshGpuStore, SkinnedMeshRenderer,
};
use glam::Mat4;

#[cfg(feature = "runtime-render")]
use crate::components::SkinRef;
#[cfg(any(test, feature = "runtime-render"))]
use crate::components::TransformAnimationTarget3D;
use crate::components::{Animator3D, PoseOutput, SkeletonRef, SocketAttachment3D};
use crate::debug::AnimatorDebug3D;
use crate::graph::eval::{EvalContext, PhysicsWorld3D, evaluate_recorded_with_instance};
use crate::graph::node::AnimationGraph3D;
#[cfg(feature = "runtime-render")]
use crate::morph::MorphTargetRef;
use crate::morph::MorphWeights;
#[cfg(feature = "runtime-render")]
use crate::morph::ScriptedMorphWeights;
use crate::motion_matching::async_query::MotionMatchAsyncQueries;
use crate::motion_matching::lod::MotionMatchLodConfig;
use crate::root_motion::RootMotionDelta;
#[cfg(any(test, feature = "runtime-render"))]
use crate::skeleton::BoneTransform;
use crate::skeleton::Skeleton3D;
use crate::skinning::{SkinningData, compute_skinning_matrices_into};
use acacia_animation_core::AnimationTagEvent;

use super::evaluation_cache::AnimationEntityEvaluationScratch;
use super::evaluation_samples::{apply_sampled_clip_morph_tracks, emit_sampled_clip_tag_events, montage_asset_state};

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

pub(super) struct AnimationRuntimeInputs<'a, 'w> {
    pub(super) skeleton_id: AssetId,
    pub(super) physics_world: Option<&'a PhysicsWorld3D>,
    pub(super) entity_global: Option<Mat4>,
    pub(super) tag_events: Option<&'a mut EventWriter<'w, AnimationTagEvent>>,
    pub(super) engine_events: Option<&'a mut acacia_events::EngineEventQueue>,
    pub(super) motion_match_lod_level: u8,
    pub(super) motion_match_lod_config: Option<&'a MotionMatchLodConfig>,
    pub(super) motion_match_async_queries: Option<&'a MotionMatchAsyncQueries>,
    pub(super) scratch: &'a mut AnimationEntityEvaluationScratch,
    /// The evaluation pass's prefetches and the shared graph being evaluated.
    pub(super) prefetch: Option<(&'a mut crate::clip_source::ClipPrefetch, &'a Arc<AnimationGraph3D>)>,
    pub(super) debug: Option<&'a mut AnimatorDebug3D>,
}

pub(super) type AnimationEvaluateItem<'a> = (
    Entity,
    &'a mut SkeletonRef,
    &'a mut Animator3D,
    &'a mut PoseOutput,
    &'a mut SkinningData,
    Option<&'a mut MorphWeights>,
    Option<&'a WorldTransform3D>,
    Option<&'a mut RootMotionDelta>,
    Option<&'a crate::ragdoll::RagdollMapping3D>,
    Option<&'a mut AnimatorDebug3D>,
);

#[cfg(any(test, feature = "runtime-render"))]
pub(super) type AnimationControllerItem<'a> = (
    Entity,
    &'a SkeletonRef,
    &'a Animator3D,
    &'a PoseOutput,
    Option<&'a MorphWeights>,
    Option<&'a SkinningData>,
);
#[cfg(feature = "runtime-render")]
pub(super) type MorphAnimationConsumerItem<'a> = (Entity, &'a mut MorphWeights, &'a MorphTargetRef);
#[cfg(feature = "runtime-render")]
pub(super) type SkinningAnimationConsumerItem<'a> = (Entity, &'a mut SkinningData, &'a SkinRef);
#[cfg(any(test, feature = "runtime-render"))]
pub(super) type AnimationParentItem<'a> = (Entity, &'a Parent);
#[cfg(any(test, feature = "runtime-render"))]
pub(super) type AnimationTargetLookupItem<'a> = (Entity, &'a TransformAnimationTarget3D);
#[cfg(any(test, feature = "runtime-render"))]
pub(super) type AnimationLocalTransformLookupItem<'a> = (Entity, &'a Transform3D);
#[cfg(feature = "runtime-render")]
pub(super) type TransformAnimationTargetApplyItem<'a> = (Entity, &'a TransformAnimationTarget3D, &'a mut Transform3D);

#[derive(Default)]
pub struct AnimationControllerOutputCache {
    #[cfg(any(test, feature = "runtime-render"))]
    pub(super) controllers: HashMap<Entity, AnimationControllerSnapshot>,
    #[cfg(any(test, feature = "runtime-render"))]
    pub(super) seen_controllers: HashSet<Entity>,
    #[cfg(any(test, feature = "runtime-render"))]
    pub(super) controller_import_scales: Vec<(Entity, f32)>,
    #[cfg(any(test, feature = "runtime-render"))]
    pub(super) controller_boundaries: HashSet<Entity>,
    #[cfg(any(test, feature = "runtime-render"))]
    pub(super) unready_controller_boundaries: HashSet<Entity>,
    #[cfg(any(test, feature = "runtime-render"))]
    pub(super) parents: HashMap<Entity, Entity>,
    #[cfg(any(test, feature = "runtime-render"))]
    pub(super) targets: HashMap<Entity, TransformAnimationTarget3D>,
    #[cfg(any(test, feature = "runtime-render"))]
    pub(super) local_transforms: HashMap<Entity, Transform3D>,
}

impl acacia_core::Resource for AnimationControllerOutputCache {}

#[cfg(feature = "runtime-render")]
#[derive(Default)]
pub struct SkinnedMorphSyncCache {
    pub(super) entries: HashMap<Entity, SkinnedMorphSyncState>,
    /// Each morph asset's target set by the asset's address. A live set holds
    /// its asset, so the address cannot name another asset meanwhile.
    pub(super) sets: HashMap<usize, Weak<MorphTargetSet>>,
    pub(super) seen: HashSet<Entity>,
    /// Entities whose static morph output was published this frame.
    pub(super) static_seen: HashSet<Entity>,
}

#[cfg(feature = "runtime-render")]
impl acacia_core::Resource for SkinnedMorphSyncCache {}

#[cfg(feature = "runtime-render")]
pub(super) struct SkinnedMorphSyncState {
    pub(super) morph_identity: usize,
    pub(super) weights: Vec<(String, f32)>,
    pub(super) scripted_weights: Vec<(String, f32)>,
    pub(super) targets: Arc<MorphTargetSet>,
    /// The targets that render, in target order; empty draws the base mesh.
    pub(super) active: Vec<MorphWeight>,
    pub(super) output_revision: u64,
}

#[cfg(feature = "runtime-render")]
pub(super) type MorphRenderResources<'a> = (
    Option<Res<'a, GpuDevice>>,
    Option<ResMut<'a, BufferStore>>,
    Option<ResMut<'a, FrameUploadBatch>>,
    Option<ResMut<'a, MeshVertexOverrideStore>>,
    Option<ResMut<'a, SkinnedMeshGpuStore>>,
);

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

pub(super) type RootMotionApplyItem<'a> = (
    Entity,
    &'a Animator3D,
    &'a mut RootMotionDelta,
    Option<&'a mut Transform3D>,
    Option<&'a mut WorldTransform3D>,
    Option<&'a crate::ragdoll::RagdollControl>,
);

#[cfg(feature = "runtime-render")]
pub(super) type SocketSourceItem<'a> = (Entity, &'a SkeletonRef, &'a PoseOutput);
#[cfg(feature = "runtime-render")]
pub(super) type SkinnedMeshSyncItem<'a> = (Entity, &'a mut SkinRef, &'a SkinningData, &'a mut SkinnedMeshRenderer);
#[cfg(feature = "runtime-render")]
pub(super) type MorphTargetSyncItem<'a> = (
    Entity,
    &'a mut MorphTargetRef,
    &'a MorphWeights,
    Option<&'a ScriptedMorphWeights>,
    &'a mut MeshFilter,
    Option<&'a mut SkinnedMeshRenderer>,
);
#[cfg(feature = "runtime-render")]
pub(super) type SocketTransformItem<'a> = (
    Entity,
    Option<&'a Transform3D>,
    Option<&'a WorldTransform3D>,
    Option<&'a Parent>,
    Option<&'a SocketAttachment3D>,
);
#[cfg(feature = "runtime-render")]
pub(super) type SocketUpdateItem<'a> = (Entity, &'a SocketAttachment3D, &'a mut WorldTransform3D);
pub(super) type TransformPropagateItem<'a> = (
    Entity,
    Option<&'a Transform3D>,
    Option<&'a mut WorldTransform3D>,
    Option<&'a Parent>,
    Option<&'a SocketAttachment3D>,
);

#[derive(Clone, Copy)]
pub(super) struct TransformSnapshot {
    pub(super) local: Option<Transform3D>,
    pub(super) global: Option<WorldTransform3D>,
    pub(super) parent: Option<Entity>,
    pub(super) global_override: bool,
}

#[cfg(feature = "runtime-render")]
#[derive(Clone)]
pub(super) struct SocketSourceSnapshot {
    pub(super) skeleton: Arc<Skeleton3D>,
    pub(super) pose: Vec<BoneTransform>,
}

#[cfg(feature = "runtime-render")]
#[derive(Clone)]
pub(super) struct SocketSourceTransformSnapshot {
    pub(super) local: Option<Transform3D>,
    pub(super) global: Option<WorldTransform3D>,
    pub(super) parent: Option<Entity>,
    pub(super) socket: Option<SocketAttachment3D>,
}

#[cfg(any(test, feature = "runtime-render"))]
#[derive(Clone)]
pub(super) struct AnimationControllerSnapshot {
    pub(super) pose: Vec<BoneTransform>,
    pub(super) morph_weights: Option<MorphWeights>,
    pub(super) skinning_matrices: Option<Vec<Mat4>>,
    pub(super) import_scale: f32,
    pub(super) model_space: Vec<Mat4>,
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
    skeleton: &Skeleton3D,
    graph: &AnimationGraph3D,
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
    skeleton: &Skeleton3D,
    graph: &AnimationGraph3D,
    animator: &mut Animator3D,
    targets: AnimationEvalTargets<'_>,
    options: AnimationEvalOptions<'_>,
    entity: Entity,
) {
    let mut scratch = AnimationEntityEvaluationScratch::default();
    evaluate_single_entity_with_runtime(
        &Arc::new(skeleton.clone()),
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
            engine_events: None,
            motion_match_lod_level: 0,
            motion_match_lod_config: None,
            motion_match_async_queries: None,
            scratch: &mut scratch,
            prefetch: None,
            debug: None,
        },
    );
}

/// [`evaluate_single_entity_with_outputs`] for an inspector: `debug` records
/// what the evaluation read, ran and sampled.
pub fn evaluate_single_entity_recorded(
    skeleton: &Arc<Skeleton3D>,
    graph: &AnimationGraph3D,
    animator: &mut Animator3D,
    targets: AnimationEvalTargets<'_>,
    options: AnimationEvalOptions<'_>,
    entity: Entity,
    debug: &mut AnimatorDebug3D,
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
            engine_events: None,
            motion_match_lod_level: 0,
            motion_match_lod_config: None,
            motion_match_async_queries: None,
            scratch: &mut scratch,
            prefetch: None,
            debug: Some(debug),
        },
    );
}

pub(super) fn evaluate_single_entity_with_runtime(
    shared_skeleton: &Arc<Skeleton3D>,
    graph: &AnimationGraph3D,
    animator: &mut Animator3D,
    mut targets: AnimationEvalTargets<'_>,
    options: AnimationEvalOptions<'_>,
    entity: Entity,
    runtime: AnimationRuntimeInputs<'_, '_>,
) {
    let skeleton: &Skeleton3D = shared_skeleton;
    let AnimationRuntimeInputs {
        skeleton_id,
        physics_world,
        entity_global,
        tag_events,
        engine_events,
        motion_match_lod_level,
        motion_match_lod_config,
        motion_match_async_queries,
        scratch,
        mut prefetch,
        mut debug,
    } = runtime;
    scratch.bind_unshared(options.asset_server, skeleton_id, skeleton, graph, animator);
    let lod = match scratch.prepare_lod(skeleton, graph, animator) {
        Ok(lod) => lod,
        Err(error) => {
            let message = error.to_string();
            if scratch.reported_sampling_errors.insert(message.clone()) {
                tracing::error!(?entity, "animation bone LOD failed: {message}");
            }
            write_rest_pose(skeleton, &mut targets.pose_output, &mut targets.skinning, scratch);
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

    scratch.arena.ensure_capacity_and_reset(max_slots, bone_count);

    let effective_dt = options.dt * animator.speed;
    for samples in scratch.active_montages.values_mut() {
        samples.clear();
    }
    if let Some(server) = options.asset_server {
        animator.advance_montages(
            effective_dt,
            |montage_id| montage_asset_state(server, montage_id),
            &mut scratch.active_montages,
            &mut scratch.ended_montages,
        );
    }
    let mut travel_scale = 0.0;
    if let (Some((prefetch, shared_graph)), Some(server)) = (&mut prefetch, options.asset_server) {
        prefetch.enter(shared_graph, animator.montage_instances(), server);
        if options.dt > 0.0 {
            travel_scale = prefetch.lookahead() / options.dt;
        }
    }
    if let Some(debug) = debug.as_deref_mut()
        && (animator.restore_revision != scratch.restore_revision
            || scratch.graph_identity != std::ptr::from_ref(graph).addr())
    {
        debug.forget_motion_matches();
    }

    let ctx = EvalContext {
        sampling: crate::clip_source::ClipSamplingContext::new(skeleton_id, std::mem::take(&mut scratch.clip_sampling))
            .with_skeleton(Arc::clone(shared_skeleton))
            .with_lod(lod.clone())
            .with_travel(travel_scale),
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
        frames_elapsed: scratch.cadence.frames_elapsed(),
    };

    // Evaluate the graph. The output slot index tells us where the final pose
    // landed in the arena.
    let eval_result = evaluate_recorded_with_instance(
        &graph.nodes,
        &mut animator.graph_instance,
        &animator.parameters,
        &mut scratch.arena,
        &ctx,
        debug.as_deref_mut(),
    );
    animator.settle_play_channels(&graph.nodes);

    if let (Some((prefetch, _)), Some(server)) = (prefetch, options.asset_server) {
        ctx.sampling.prefetch(prefetch, server);
    }
    scratch.clip_sampling = ctx.sampling.into_scratch();
    let mut current_errors = HashSet::new();
    for diagnostic in &eval_result.diagnostics {
        if matches!(diagnostic.error, crate::ClipSampleError::Unavailable { .. }) {
            continue;
        }
        let message = diagnostic.to_string();
        if !scratch.reported_sampling_errors.contains(&message) {
            let graph = animator.graph_instance.graph_id();
            if matches!(diagnostic.error, crate::ClipSampleError::SegmentPending { .. }) {
                tracing::debug!(?entity, %graph, "animation pose waits for streaming: {message}");
            } else {
                tracing::error!(?entity, %graph, "animation sampling failed: {message}");
            }
        }
        current_errors.insert(message);
    }
    scratch.reported_sampling_errors = current_errors;

    let tag_events = if std::mem::take(&mut animator.graph_instance.runtime.silence_tags) {
        None
    } else {
        tag_events
    };
    emit_sampled_clip_tag_events(
        animator,
        entity,
        &eval_result.sampled_clips,
        &scratch.active_montages,
        options.asset_server,
        tag_events,
        engine_events,
        &mut scratch.sampled_assets,
        &mut scratch.sampled_sections,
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
        let len = targets.pose_output.local_transforms.len().min(skeleton.rest_pose.len());
        let changed = targets.pose_output.local_transforms[..len] != skeleton.rest_pose[..len];
        targets.pose_output.local_transforms[..len].copy_from_slice(&skeleton.rest_pose[..len]);
        changed
    };

    // Compute skinning matrices from the resulting local-space poses.
    if pose_changed || !scratch.has_evaluated || targets.skinning.matrices.len() != skeleton.bone_count as usize {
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

    if let Some(debug) = debug {
        debug.record_evaluation(
            animator.graph_instance.graph_id(),
            &animator.parameters,
            &eval_result.sampled_clips,
        );
    }
    // Reset triggers so they only fire for one evaluation frame.
    animator.parameters.reset_triggers();
    scratch.finish_evaluation(skeleton, graph, animator, pose_changed);
}

pub(super) fn write_rest_pose(
    skeleton: &Skeleton3D,
    pose_output: &mut impl DerefMut<Target = PoseOutput>,
    skinning: &mut impl DerefMut<Target = SkinningData>,
    scratch: &mut AnimationEntityEvaluationScratch,
) -> bool {
    let len = pose_output.local_transforms.len().min(skeleton.rest_pose.len());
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

pub(super) fn clear_root_motion(root_motion: Option<&mut impl DerefMut<Target = RootMotionDelta>>) {
    if let Some(delta) = root_motion
        && delta.moves()
    {
        **delta = RootMotionDelta::default();
    }
}

pub(super) fn resolve_graph_asset(
    server: &AssetServer,
    animator: &mut MutRef<'_, Animator3D>,
) -> Option<Arc<AnimationGraph3D>> {
    let graph_id = animator.graph_instance.graph_id();
    if graph_id == AssetId::NIL {
        return None;
    }

    if let Some(graph) = animator.graph_instance.graph.get() {
        if !animator.is_synced_to(&graph) {
            animator.sync_to_graph(&graph);
        }
        return Some(graph);
    }

    match server.get_handle::<AnimationGraph3D>(graph_id) {
        Some(handle) => {
            animator.set_graph_handle(handle);
        }
        _ => {
            if animator.graph_instance.graph.state() == AssetState::NotLoaded && server.has_catalog_entry(graph_id) {
                animator.set_graph_handle(server.load::<AnimationGraph3D>(graph_id));
            }
        }
    }

    let graph = animator.graph_instance.graph.get()?;
    animator.sync_to_graph(&graph);
    Some(graph)
}
