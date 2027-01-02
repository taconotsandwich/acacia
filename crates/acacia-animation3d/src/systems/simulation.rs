use acacia_app::Time;
use acacia_app::engine::TimeState;
use acacia_core::{AssetId, AssetState};
use acacia_ecs::system::param::{EventWriter, Query, Res, ResMut};
use acacia_ecs::{Active, FixedTimestep};
use acacia_loader::AssetServer;

use crate::components::{Animator3D, SocketAttachment3D};
use crate::graph::eval::PhysicsWorld3D;
use crate::motion_matching::async_query::MotionMatchAsyncQueries;
use crate::motion_matching::lod::MotionMatchLodConfig;
use crate::skeleton::Skeleton3D;
use acacia_animation_core::AnimationLodMode;
use acacia_animation_core::AnimationTagEvent;
use acacia_animation_core::AnimationUpdateMode;

use super::cadence::{AnimationCadence, AnimationEvaluationCadence, cadence_due};
use super::evaluation::{
    AnimationEvalOptions, AnimationEvalTargets, AnimationEvaluateItem, AnimationGraphSkeletonMismatchReports,
    AnimationRuntimeInputs, clear_root_motion, evaluate_single_entity_with_runtime, resolve_graph_asset,
    write_rest_pose,
};
use super::evaluation_cache::AnimationEvaluationCache;
use super::lod::AnimationBindingSource;
use super::socket_attachments::global_transform_to_mat4;

// ---------------------------------------------------------------------------
// animation_evaluate system
// ---------------------------------------------------------------------------

/// Main animation evaluation system.
///
/// For each entity with [`SkeletonRef`], [`Animator3D`], [`PoseOutput`], and
/// [`SkinningData`], evaluate the animation graph and write results to
/// `PoseOutput` and `SkinningData`.
///
/// The frame and fixed schedules call the same evaluator with distinct clocks.
/// Render-only frames never enter this system.
#[allow(clippy::too_many_arguments)]
pub(crate) fn animation_evaluate<const FIXED: bool>(
    (mut query, sockets): (
        Query<AnimationEvaluateItem<'_>, Active>,
        Query<&SocketAttachment3D, Active>,
    ),
    time: Res<Time>,
    fixed: Option<Res<FixedTimestep>>,
    server: Res<AssetServer>,
    physics_world: Option<Res<PhysicsWorld3D>>,
    (motion_lod, cadence): (Res<MotionMatchLodConfig>, Res<AnimationEvaluationCadence>),
    motion_async_queries: Res<MotionMatchAsyncQueries>,
    mut tag_events: EventWriter<AnimationTagEvent>,
    mut mismatch_reports: ResMut<AnimationGraphSkeletonMismatchReports>,
    mut evaluation_cache: ResMut<AnimationEvaluationCache>,
    streaming: (
        Res<crate::clip_source::ClipStreamingBudget>,
        ResMut<crate::clip_source::ClipStreamingStats>,
        Option<ResMut<acacia_events::EngineEventQueue>>,
    ),
) {
    let mode = if FIXED {
        AnimationUpdateMode::Fixed
    } else {
        AnimationUpdateMode::Frame
    };
    let fixed_step = FIXED
        .then(|| fixed.as_deref().map(|fixed| fixed.fixed_delta_secs))
        .flatten();
    let physics_world = physics_world.as_deref();
    let evaluation_frame = evaluation_cache.begin_frame();
    let mut bindings = std::mem::take(&mut evaluation_cache.bindings);
    bindings.begin_pass(sockets.iter());
    let (budget, mut stats, mut engine_events) = streaming;
    let mut prefetch = evaluation_cache.begin_prefetch(FIXED, &budget);

    for (
        entity,
        mut skeleton_ref,
        mut animator,
        mut pose_output,
        mut skinning,
        mut morph_weights,
        global,
        mut root_motion,
        ragdoll,
        mut debug,
    ) in query.iter_mut()
    {
        let scratch = evaluation_cache.get(entity, evaluation_frame);
        if animator.update_mode != mode {
            continue;
        }
        let skeleton_id = skeleton_ref.skeleton.id();
        if skeleton_ref.skeleton.get().is_none() && skeleton_id != AssetId::NIL {
            match server.get_handle::<Skeleton3D>(skeleton_id) {
                Some(handle) => {
                    skeleton_ref.skeleton = handle;
                }
                _ => {
                    if skeleton_ref.skeleton.state() == AssetState::NotLoaded && server.has_catalog_entry(skeleton_id) {
                        skeleton_ref.skeleton = server.load::<Skeleton3D>(skeleton_id);
                    }
                }
            }
        }

        let Some(skeleton_arc) = skeleton_ref.skeleton.get() else {
            scratch.binding = None;
            scratch.lod_binding_key = None;
            scratch.pose_history.clear();
            if !skinning.matrices.is_empty() {
                skinning.matrices.clear();
            }
            if let Some(mut weights) = morph_weights
                && !weights.weights.is_empty()
            {
                weights.weights.clear();
            }
            clear_root_motion(root_motion.as_mut());
            continue;
        };
        let skeleton: &Skeleton3D = &skeleton_arc;
        if scratch.skeleton_identity != std::ptr::from_ref(skeleton).addr() {
            scratch.pose_history.clear();
        }

        let Some(graph) = resolve_graph_asset(&server, &mut animator) else {
            let pose_changed = write_rest_pose(skeleton, &mut pose_output, &mut skinning, scratch);
            scratch.finish_without_evaluation(skeleton, None, &animator, pose_changed);
            scratch
                .pose_history
                .commit(&pose_output, morph_weights.as_deref(), mode);
            if animator.graph_instance.graph_id() != AssetId::NIL
                && matches!(
                    animator.graph_instance.graph.state(),
                    AssetState::Missing | AssetState::Failed
                )
                && let Some(mut weights) = morph_weights
                && !weights.weights.is_empty()
            {
                weights.weights.clear();
            }
            clear_root_motion(root_motion.as_mut());
            continue;
        };

        if graph.skeleton_id != AssetId::NIL && skeleton_id != AssetId::NIL && graph.skeleton_id != skeleton_id {
            let pose_changed = write_rest_pose(skeleton, &mut pose_output, &mut skinning, scratch);
            scratch.finish_without_evaluation(skeleton, Some(&graph), &animator, pose_changed);
            scratch
                .pose_history
                .commit(&pose_output, morph_weights.as_deref(), mode);
            clear_root_motion(root_motion.as_mut());
            let graph_id = animator.graph_instance.graph_id();
            if mismatch_reports.should_report(graph_id, skeleton_id) {
                tracing::error!(
                    "animation graph asset {graph_id} was authored for skeleton {} but the entity uses skeleton {skeleton_id}; the graph will not be evaluated",
                    graph.skeleton_id
                );
            }
            continue;
        }

        let source = AnimationBindingSource {
            server: Some(&server),
            skeleton_id,
            entity: Some(entity),
            ragdoll,
        };
        bindings.bind(source, &skeleton_arc, &graph, &mut animator, scratch);
        let interval = cadence.animator_interval(FIXED, &animator, ragdoll.is_some());
        // Physics overwrites PoseOutput after evaluation. Always regenerate the
        // graph pose for coupling, including a graph consisting only of rest.
        if ragdoll.is_none() && !scratch.needs_evaluation(skeleton, &graph, &animator) {
            if let Some(debug) = debug.as_deref_mut() {
                debug.record_settled(animator.graph_instance.graph_id(), &animator.parameters);
            }
            if interval.is_some_and(|interval| interval > 1 || scratch.cadence_alpha().is_some()) {
                // The drawn pose keeps moving toward the evaluated one.
                scratch.cadence.count_frame();
            } else {
                scratch
                    .pose_history
                    .commit(&pose_output, morph_weights.as_deref(), mode);
            }
            clear_root_motion(root_motion.as_mut());
            continue;
        }
        // A fixed step is game time; the animator's clock takes what that
        // step is on it, and a frame what the clock moved by.
        let dt = match fixed_step {
            Some(step) => TimeState::of(&time)
                .fixed_step_secs(animator.clock, step)
                .unwrap_or(0.0) as f32,
            None => time.clock(animator.clock).map_or(0.0, |state| state.delta_time),
        };
        let interval = interval.unwrap_or(1);
        if interval > 1
            && !scratch.cadence_structural_change(skeleton, &graph, &animator)
            && !cadence_due(time.frame_count(), entity, interval)
        {
            scratch.cadence.count_frame();
            scratch.cadence.skipped_dt += dt;
            clear_root_motion(root_motion.as_mut());
            prefetch.keep(
                &graph,
                animator.montage_instances(),
                &mut scratch.clip_sampling.streams,
                &server,
            );
            continue;
        }
        let restored = animator.restore_revision != scratch.restore_revision;
        if FIXED || restored {
            // A restore drops the time skipped on the timeline before it.
            scratch.cadence = AnimationCadence::default();
        }
        let dt = scratch.cadence.evaluation_dt(dt);
        let restart = restored || !scratch.pose_history.initialized;
        if interval > 1 && !restart {
            let alpha = scratch.cadence_alpha().unwrap_or(1.0);
            scratch
                .pose_history
                .hold_drawn(&pose_output, morph_weights.as_deref(), alpha);
        }

        let motion_match_lod_level = motion_match_lod_level(&animator);
        evaluate_single_entity_with_runtime(
            &skeleton_arc,
            &graph,
            &mut animator,
            AnimationEvalTargets {
                pose_output: &mut pose_output,
                skinning: &mut skinning,
                root_motion: root_motion.as_deref_mut(),
                morph_weights: morph_weights.as_deref_mut(),
            },
            AnimationEvalOptions {
                dt,
                asset_server: Some(&server),
            },
            entity,
            AnimationRuntimeInputs {
                skeleton_id,
                physics_world,
                entity_global: global.map(|transform| global_transform_to_mat4(*transform)),
                tag_events: Some(&mut tag_events),
                engine_events: engine_events.as_deref_mut(),
                motion_match_lod_level,
                motion_match_lod_config: Some(&motion_lod),
                motion_match_async_queries: Some(&motion_async_queries),
                scratch,
                prefetch: Some((&mut prefetch, &graph)),
                debug: debug.as_deref_mut(),
            },
        );
        if interval > 1 {
            scratch
                .pose_history
                .push_cadenced(&pose_output, morph_weights.as_deref(), restart);
        } else {
            scratch
                .pose_history
                .commit(&pose_output, morph_weights.as_deref(), mode);
        }
        scratch.cadence = AnimationCadence {
            interval,
            ..AnimationCadence::default()
        };
    }
    let removed = evaluation_cache.finish_frame(evaluation_frame);
    // An animator this pass no longer yields never consumes its pending queries.
    motion_async_queries.cancel_entities(removed);
    bindings.release_unused();
    evaluation_cache.bindings = bindings;
    evaluation_cache.finish_prefetch(FIXED, prefetch, &server, &mut stats);
}

/// The level motion matching throttles its queries by. The view may pick any
/// animator's bones, but a fixed-step animator in View mode queries as at
/// level 0, so the camera never changes when it queries.
fn motion_match_lod_level(animator: &Animator3D) -> u8 {
    match (animator.update_mode, animator.lod_mode) {
        (AnimationUpdateMode::Fixed, AnimationLodMode::View) => 0,
        _ => animator.lod_level,
    }
}
