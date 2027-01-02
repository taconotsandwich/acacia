//! `Frame` (`Phase::LateUpdate`) and `Fixed` (`Phase::FixedUpdate`) evaluation
//! system for [`Animator2D`].

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use acacia_animation_core::engine::{animation_tag_event_new, push_animation_tag_engine_event};
use acacia_animation_core::{AnimationTagEvent, AnimationTagSample, AnimationUpdateMode, LoopMode};
use acacia_app::Time;
use acacia_app::engine::TimeState;
use acacia_core::playback::PlaybackResult;
use acacia_core::{Asset, AssetId, AssetState, Entity};
use acacia_ecs::system::param::{EventWriter, Query, Res, ResMut};
use acacia_ecs::{Active, FixedTimestep};
use acacia_loader::{AssetServer, Handle};

use crate::graph::AnimationGraph2D;
use crate::graph::eval::{
    ActiveMontageSample2D, EvalContext2D, SampledClipRange2D, evaluate_graph_2d, resolve_clip_2d,
};
use crate::graph::pose_ops::PoseArena2D;
use crate::montage::{Montage2D, MontageAssetState2D};
use crate::skeleton::{
    RuntimeSkinData2D, RuntimeSkinTable2D, Skeleton2D, SkeletonConstraintContext2D, SkeletonConstraintState2D,
    SkeletonPose2D, evaluate_pose_with_constraints,
};
use crate::tracks::{AnimationClip2D, TrackMixerApplyContext2D, TrackPlayOptions2D, TrackTagNotification2D};

use super::component::Animator2D;

/// Schedule set name for 2D skeletal evaluation in `Phase::LateUpdate` and
/// `Phase::FixedUpdate`.
pub const ANIM_EVALUATE_2D_SET: &str = "AnimEvaluate2D";

/// Evaluates active [`Animator2D`] entities matching `FIXED` (`Fixed` vs `Frame`
/// [`AnimationUpdateMode`]), advancing multi-track clips, solving constraints,
/// updating [`acacia_core::playback::PlaybackTable`] outcomes, and emitting
/// [`AnimationTagEvent`]s. Rendering never runs this system.
pub fn animator_2d_evaluate_system<const FIXED: bool>(
    mut animators: Query<'_, (Entity, &'static mut Animator2D), Active>,
    time: Option<Res<'_, Time>>,
    fixed: Option<Res<'_, FixedTimestep>>,
    server: Option<Res<'_, AssetServer>>,
    runtime_skins: Option<Res<'_, RuntimeSkinTable2D>>,
    mut tag_events: EventWriter<'_, AnimationTagEvent>,
    mut engine_events: Option<ResMut<'_, acacia_events::EngineEventQueue>>,
) {
    let mode = if FIXED {
        AnimationUpdateMode::Fixed
    } else {
        AnimationUpdateMode::Frame
    };
    let fixed_step = FIXED.then(|| fixed.as_deref().map(|f| f.fixed_delta_secs)).flatten();
    let server_ref = server.as_deref();
    let runtime_skins_ref = runtime_skins.as_deref();

    for (entity, mut animator) in animators.iter_mut() {
        if animator.update_mode != mode {
            continue;
        }
        let dt = if FIXED {
            match (time.as_deref(), fixed_step) {
                (Some(t), Some(step)) => TimeState::of(t).fixed_step_secs(animator.clock, step).unwrap_or(0.0) as f32,
                _ => 0.0,
            }
        } else {
            time.as_deref()
                .and_then(|t| t.clock(animator.clock))
                .map_or(0.0, |state| state.delta_time)
        };

        evaluate_entity(
            entity,
            &mut animator,
            dt,
            server_ref,
            runtime_skins_ref,
            &mut tag_events,
            engine_events.as_deref_mut(),
        );
    }
}

fn resolve_upgraded_handle<T: Asset>(current: &Handle<T>, server: Option<&AssetServer>) -> Option<Handle<T>> {
    let id = current.id();
    if id == AssetId::NIL || current.get().is_some() {
        return None;
    }
    let srv = server?;
    if let Some(existing) = srv.get_handle::<T>(id) {
        if current.state() == AssetState::NotLoaded && existing.state() != AssetState::NotLoaded {
            return Some(existing);
        }
        return existing.get().is_some().then_some(existing);
    }
    if current.state() == AssetState::NotLoaded && srv.has_catalog_entry(id) {
        return Some(srv.load::<T>(id));
    }
    None
}

fn handle_is_lost<T: Asset>(handle: &Handle<T>, server: Option<&AssetServer>) -> bool {
    match handle.state() {
        AssetState::Failed | AssetState::Missing => true,
        AssetState::NotLoaded => match server {
            Some(srv) => !srv.has_catalog_entry(handle.id()) && srv.get_handle::<T>(handle.id()).is_none(),
            None => true,
        },
        _ => false,
    }
}

fn has_runtime_state_to_clear(animator: &Animator2D) -> bool {
    animator.bound_skeleton_ptr != 0
        || animator.pose.bone_count() > 0
        || animator.pose.slot_count() > 0
        || animator.mixer.has_any_entries_or_tags()
}

fn clear_lost_skeleton_state(anim: &mut Animator2D) {
    for track in 0..anim.mixer.track_count() {
        let exited = anim.mixer.clear_track_with_result(track, PlaybackResult::TargetLost);
        anim.pending_tags.extend(exited);
    }
    anim.mixer.drain_playback_outcomes(&mut anim.playbacks);
    anim.clip_handles.clear();
    anim.referenced_clips_scratch.clear();
    anim.loaded_clips_scratch.clear();
    anim.failed_clips_scratch.clear();
    anim.pose = SkeletonPose2D::empty();
    anim.constraint_state = SkeletonConstraintState2D::empty();
    anim.deform_state.reset();
    anim.graph_instance.runtime.pose_arena_scratch.clear();
    anim.graph_instance.runtime.active_montages_scratch.clear();
    anim.bound_skeleton_ptr = 0;
    anim.resolved_clip_refs = 0;
    anim.pose_dirty = false;
}

pub(crate) fn is_clip_loaded_for_skeleton(
    handles: &BTreeMap<uuid::Uuid, Handle<AnimationClip2D>>,
    clip_id: AssetId,
    skeleton_id: AssetId,
) -> bool {
    handles
        .get(&clip_id.value())
        .and_then(Handle::get)
        .is_some_and(|c| c.skeleton_id() == AssetId::NIL || c.skeleton_id() == skeleton_id)
}

fn emit_notifications(
    entity: Entity,
    notifications: impl IntoIterator<Item = TrackTagNotification2D>,
    tag_events: &mut EventWriter<'_, AnimationTagEvent>,
    mut engine_events: Option<&mut acacia_events::EngineEventQueue>,
) {
    for note in notifications {
        if let Some(queue) = engine_events.as_deref_mut() {
            push_animation_tag_engine_event(queue, entity, &note.tag_name, note.event_type, &note.payload);
        }
        tag_events.send(animation_tag_event_new(
            entity,
            note.tag_name,
            note.event_type,
            note.payload,
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn evaluate_entity(
    entity: Entity,
    animator: &mut acacia_ecs::MutRef<'_, Animator2D>,
    dt: f32,
    server: Option<&AssetServer>,
    runtime_skins: Option<&RuntimeSkinTable2D>,
    tag_events: &mut EventWriter<'_, AnimationTagEvent>,
    engine_events: Option<&mut acacia_events::EngineEventQueue>,
) {
    let skeleton_id = animator.skeleton.id();
    if skeleton_id == AssetId::NIL {
        if !has_runtime_state_to_clear(animator) && animator.pending_tags.is_empty() {
            return;
        }
        let anim = &mut **animator;
        clear_lost_skeleton_state(anim);
        if !anim.pending_tags.is_empty() {
            emit_notifications(entity, anim.pending_tags.drain(..), tag_events, engine_events);
        }
        return;
    }

    let upgraded_skeleton = resolve_upgraded_handle(&animator.skeleton, server);
    let effective_skeleton_handle = upgraded_skeleton.as_ref().unwrap_or(&animator.skeleton);
    let Some(skeleton_arc) = effective_skeleton_handle.get() else {
        let lost = handle_is_lost(effective_skeleton_handle, server);
        let needs_clear = lost && has_runtime_state_to_clear(animator);
        if !needs_clear && upgraded_skeleton.is_none() && animator.pending_tags.is_empty() {
            return;
        }
        let anim = &mut **animator;
        if let Some(new_handle) = upgraded_skeleton {
            anim.skeleton = new_handle;
        }
        if needs_clear {
            clear_lost_skeleton_state(anim);
        }
        if !anim.pending_tags.is_empty() {
            emit_notifications(entity, anim.pending_tags.drain(..), tag_events, engine_events);
        }
        return;
    };

    let skel_ptr = Arc::as_ptr(&skeleton_arc) as usize;

    let upgraded_skin = resolve_upgraded_handle(&animator.skin, server);
    let effective_skin_handle = upgraded_skin.as_ref().unwrap_or(&animator.skin);
    let skin_arc = effective_skin_handle
        .get()
        .filter(|s| s.skeleton_id() == AssetId::NIL || s.skeleton_id() == skeleton_id);
    let skin_ptr = skin_arc.as_ref().map_or(0, |s| Arc::as_ptr(s) as usize);

    let runtime_skin_arc = runtime_skins
        .and_then(|table| table.get(animator.runtime_skin))
        .filter(|cs| cs.skeleton_id() == AssetId::NIL || cs.skeleton_id() == skeleton_id);
    let runtime_skin_rev = runtime_skin_arc.as_deref().map_or(0, RuntimeSkinData2D::revision);

    let upgraded_clip = resolve_upgraded_handle(&animator.clip, server);
    let upgraded_graph = resolve_upgraded_handle(&animator.graph_instance.graph, server);
    let effective_graph_handle = upgraded_graph.as_ref().unwrap_or(&animator.graph_instance.graph);
    let graph_arc = effective_graph_handle.get();
    let has_graph_work =
        graph_arc.is_some() || !animator.montage_instances.is_empty() || !animator.outgoing_montages.is_empty();
    let wants_auto_play = !animator.initial_clip_started
        && animator.auto_play
        && animator.clip.id() != AssetId::NIL
        && animator.graph_instance.graph_id() == AssetId::NIL
        && animator.mixer.track(0).is_none();

    let binding_changed = animator.bound_skeleton_ptr != skel_ptr
        || animator.bound_skin_ptr != skin_ptr
        || animator.bound_runtime_skin != animator.runtime_skin
        || animator.bound_runtime_skin_rev != runtime_skin_rev;
    let flip_changed = animator.pose.flip_x() != animator.flip_x || animator.pose.flip_y() != animator.flip_y;
    let handle_upgraded =
        upgraded_skeleton.is_some() || upgraded_skin.is_some() || upgraded_clip.is_some() || upgraded_graph.is_some();
    let physics_stepping = !skeleton_arc.physics_constraints().is_empty() && dt > 0.0;

    if !binding_changed
        && !flip_changed
        && !animator.pose_dirty
        && !wants_auto_play
        && !handle_upgraded
        && !has_graph_work
        && animator.pending_tags.is_empty()
        && !physics_stepping
    {
        let mut any_clip_upgrade = false;
        let mut any_clip_failed = false;
        let mut current_resolved_refs = 0usize;
        animator
            .mixer
            .for_each_clip_ref(|clip_id| match animator.clip_handles.get(&clip_id.value()) {
                Some(h) => {
                    if let Some(loaded) = h.get() {
                        if loaded.skeleton_id() != AssetId::NIL && loaded.skeleton_id() != skeleton_id {
                            any_clip_failed = true;
                        } else {
                            current_resolved_refs += 1;
                        }
                    } else if resolve_upgraded_handle(h, server).is_some() {
                        any_clip_upgrade = true;
                    } else if handle_is_lost(h, server) {
                        any_clip_failed = true;
                    }
                }
                None => {
                    if server.is_some() {
                        any_clip_upgrade = true;
                    } else {
                        any_clip_failed = true;
                    }
                }
            });
        let active_stepping = dt > 0.0
            && animator.speed > 0.0
            && animator
                .mixer
                .has_resolvable_step_work(|id| is_clip_loaded_for_skeleton(&animator.clip_handles, id, skeleton_id));
        if !any_clip_upgrade
            && !any_clip_failed
            && current_resolved_refs == animator.resolved_clip_refs
            && !active_stepping
        {
            return;
        }
    }

    let anim = &mut **animator;
    if let Some(new_skel) = upgraded_skeleton {
        anim.skeleton = new_skel;
    }
    if let Some(new_skin) = upgraded_skin {
        anim.skin = new_skin;
    }
    if let Some(new_clip) = upgraded_clip {
        anim.clip = new_clip;
    }
    if let Some(new_graph) = upgraded_graph {
        anim.graph_instance.graph = new_graph;
    }

    if anim.bound_skeleton_ptr != skel_ptr {
        anim.pose = SkeletonPose2D::new(&skeleton_arc);
        anim.constraint_state = SkeletonConstraintState2D::new(&skeleton_arc);
        anim.deform_state.reset();
        anim.graph_instance.runtime.pose_arena_scratch.clear();
        anim.bound_skeleton_ptr = skel_ptr;
    }
    anim.bound_skin_ptr = skin_ptr;
    anim.bound_runtime_skin = anim.runtime_skin;
    anim.bound_runtime_skin_rev = runtime_skin_rev;
    anim.pose.set_flip(anim.flip_x, anim.flip_y);
    let _ = anim.mixer.set_speed(anim.speed);

    if wants_auto_play {
        let initial_handle = anim.clip.clone();
        let initial_id = initial_handle.id();
        let opts = TrackPlayOptions2D::default().with_loop_mode(anim.loop_mode);
        if anim.mixer.set_animation(0, initial_id, opts).is_ok() {
            anim.clip_handles.insert(initial_id.value(), initial_handle);
        }
        anim.initial_clip_started = true;
    }

    anim.mixer
        .collect_referenced_clip_ids_into(&mut anim.referenced_clips_scratch);
    anim.loaded_clips_scratch.clear();
    anim.failed_clips_scratch.clear();
    for i in 0..anim.referenced_clips_scratch.len() {
        let clip_id = anim.referenced_clips_scratch[i];
        let entry_handle = anim
            .clip_handles
            .entry(clip_id.value())
            .or_insert_with(|| match server {
                Some(srv) => srv.get_handle::<AnimationClip2D>(clip_id).unwrap_or_else(|| {
                    if srv.has_catalog_entry(clip_id) {
                        srv.load::<AnimationClip2D>(clip_id)
                    } else {
                        Handle::new(clip_id)
                    }
                }),
                None => Handle::new(clip_id),
            });
        if let Some(upgraded) = resolve_upgraded_handle(entry_handle, server) {
            *entry_handle = upgraded;
        }
        if let Some(clip_arc) = entry_handle.get() {
            if clip_arc.skeleton_id() != AssetId::NIL && clip_arc.skeleton_id() != skeleton_id {
                anim.failed_clips_scratch.push(clip_id);
            } else {
                anim.loaded_clips_scratch.push((clip_id, clip_arc));
            }
        } else if handle_is_lost(entry_handle, server) {
            anim.failed_clips_scratch.push(clip_id);
        }
    }

    if !anim.failed_clips_scratch.is_empty() {
        for i in 0..anim.failed_clips_scratch.len() {
            let failed_id = anim.failed_clips_scratch[i];
            let exited = anim.mixer.fail_missing_clip(failed_id);
            anim.pending_tags.extend(exited);
        }
        anim.failed_clips_scratch.clear();
    }

    let ctx = TrackMixerApplyContext2D {
        skin: skin_arc.as_deref(),
        runtime_skin: runtime_skin_arc.as_deref(),
        delta_seconds: dt,
    };
    let graph_evaluated = match graph_arc {
        Some(graph) => evaluate_loaded_graph_and_montages(anim, &graph, &skeleton_arc, &ctx, server, dt),
        None => false,
    };

    let loaded_slice = &anim.loaded_clips_scratch;
    let step_tags = if graph_evaluated {
        if anim.mixer.active_track_count() > 0 {
            anim.mixer.step_layer_onto_without_constraints(
                &skeleton_arc,
                &mut anim.pose,
                &mut anim.deform_state,
                &mut anim.constraint_state,
                &ctx,
                |id| {
                    loaded_slice
                        .binary_search_by_key(&id.value(), |(k, _)| k.value())
                        .ok()
                        .map(|idx| loaded_slice[idx].1.as_ref())
                },
            )
        } else {
            Vec::new()
        }
    } else {
        anim.mixer.step_without_constraints(
            &skeleton_arc,
            &mut anim.pose,
            &mut anim.deform_state,
            &mut anim.constraint_state,
            &ctx,
            |id| {
                loaded_slice
                    .binary_search_by_key(&id.value(), |(k, _)| k.value())
                    .ok()
                    .map(|idx| loaded_slice[idx].1.as_ref())
            },
        )
    };
    anim.apply_persistent_overrides(&skeleton_arc);
    {
        let deform_ref = &anim.deform_state;
        let ffd_lookup = |slot: u16, attachment: &str| deform_ref.offsets(slot, attachment);
        let constraint_ctx = SkeletonConstraintContext2D {
            skin: ctx.skin,
            runtime_skin: ctx.runtime_skin,
            delta_seconds: if dt.is_finite() && dt > 0.0 { dt } else { 0.0 },
            ffd_lookup: Some(&ffd_lookup),
        };
        evaluate_pose_with_constraints(
            &skeleton_arc,
            &mut anim.pose,
            &mut anim.constraint_state,
            &constraint_ctx,
        );
    }
    anim.loaded_clips_scratch.clear();
    anim.pending_tags.extend(step_tags);

    anim.mixer.drain_playback_outcomes(&mut anim.playbacks);
    anim.mixer
        .collect_referenced_clip_ids_into(&mut anim.referenced_clips_scratch);
    anim.prune_clip_handles_against_referenced();
    let mut resolved_refs = 0usize;
    anim.mixer.for_each_clip_ref(|id| {
        if is_clip_loaded_for_skeleton(&anim.clip_handles, id, skeleton_id) {
            resolved_refs += 1;
        }
    });
    anim.resolved_clip_refs = resolved_refs;
    anim.pose_dirty = false;

    if !anim.pending_tags.is_empty() {
        emit_notifications(entity, anim.pending_tags.drain(..), tag_events, engine_events);
    }
}

fn evaluate_loaded_graph_and_montages(
    anim: &mut Animator2D,
    graph: &Arc<AnimationGraph2D>,
    skeleton_arc: &Skeleton2D,
    ctx: &TrackMixerApplyContext2D<'_>,
    server: Option<&AssetServer>,
    dt: f32,
) -> bool {
    if !anim.is_synced_to(graph) {
        anim.sync_to_graph(graph);
    }
    let scaled_dt = if dt.is_finite() && dt > 0.0 {
        dt * anim.speed
    } else {
        0.0
    };
    let mut active_montage_samples = std::mem::take(&mut anim.graph_instance.runtime.active_montages_scratch);
    active_montage_samples.clear();
    anim.advance_montages(
        scaled_dt,
        |montage_id| resolve_montage_state(server, montage_id),
        &mut active_montage_samples,
    );
    let mut arena = std::mem::replace(
        &mut anim.graph_instance.runtime.pose_arena_scratch,
        PoseArena2D::empty(),
    );
    arena.prepare(
        usize::from(graph.max_concurrent_poses()).max(1),
        skeleton_arc,
        ctx.skin,
        ctx.runtime_skin,
    );
    let eval_ctx = EvalContext2D {
        delta_time: scaled_dt,
        skeleton: skeleton_arc,
        skin: ctx.skin,
        runtime_skin: ctx.runtime_skin,
        asset_server: server,
        active_montages: (!active_montage_samples.is_empty()).then_some(&active_montage_samples),
    };
    let eval_result = evaluate_graph_2d(
        graph.nodes(),
        &mut anim.graph_instance,
        &anim.parameters,
        &mut arena,
        &eval_ctx,
    );
    anim.settle_play_channels(graph.nodes());
    anim.parameters.reset_triggers();

    let mut graph_evaluated = false;
    if let Some(out_slot) = eval_result.output_slot {
        let slot = arena.slot(out_slot);
        anim.pose.copy_from(&slot.pose);
        anim.pose.set_flip(anim.flip_x, anim.flip_y);
        anim.deform_state.copy_from(&slot.deform);
        anim.constraint_state
            .ik_overrides
            .clone_from(&slot.constraints.ik_overrides);
        anim.constraint_state
            .transform_overrides
            .clone_from(&slot.constraints.transform_overrides);
        anim.constraint_state
            .path_overrides
            .clone_from(&slot.constraints.path_overrides);
        anim.constraint_state
            .physics_overrides
            .clone_from(&slot.constraints.physics_overrides);
        graph_evaluated = true;
    }

    if !anim.graph_instance.runtime.silence_tags {
        collect_graph_and_montage_tags(anim, &eval_result.sampled_clips, &active_montage_samples, server);
    }
    anim.graph_instance.runtime.pose_arena_scratch = arena;
    anim.graph_instance.runtime.active_montages_scratch = active_montage_samples;
    graph_evaluated
}

fn collect_graph_and_montage_tags(
    anim: &mut Animator2D,
    sampled_clips: &[SampledClipRange2D],
    active_montage_samples: &HashMap<String, Vec<ActiveMontageSample2D>>,
    server: Option<&AssetServer>,
) {
    let mut loaded_graph_clips: Vec<(Arc<AnimationClip2D>, f32, f32, LoopMode)> = Vec::new();
    for range in sampled_clips {
        if let Some(clip) = resolve_clip_2d(server, range.clip_id) {
            loaded_graph_clips.push((clip, range.previous_cursor, range.cursor, range.loop_mode));
        }
    }
    let mut loaded_montage_sections: Vec<(Arc<Montage2D>, u16, f32, f32, bool)> = Vec::new();
    for samples in active_montage_samples.values() {
        for sample in samples {
            if let MontageAssetState2D::Ready(montage) = resolve_montage_state(server, sample.montage_id) {
                if let Some(exit) = sample.left_section {
                    loaded_montage_sections.push((Arc::clone(&montage), exit.section, exit.from, exit.to, false));
                }
                loaded_montage_sections.push((montage, sample.section, sample.previous_cursor, sample.cursor, true));
            }
        }
    }
    let mut tag_samples: Vec<AnimationTagSample<'_>> = Vec::new();
    for (clip, prev, cur, loop_mode) in &loaded_graph_clips {
        if !clip.tags().is_empty() {
            tag_samples.push(AnimationTagSample {
                tags: clip.tags(),
                previous_cursor: *prev,
                cursor: *cur,
                duration: clip.duration(),
                loop_mode: *loop_mode,
                lands: true,
            });
        }
    }
    for (montage, sec_idx, prev, cur, lands) in &loaded_montage_sections {
        if let Some(section) = montage.sections().get(usize::from(*sec_idx))
            && !section.tags().is_empty()
        {
            let start = section.clip_start();
            let span = section.clip_end() - start;
            tag_samples.push(AnimationTagSample {
                tags: section.tags(),
                previous_cursor: *prev - start,
                cursor: *cur - start,
                duration: span,
                loop_mode: LoopMode::Once,
                lands: *lands,
            });
        }
    }
    let graph_events = anim.graph_tag_tracker.update_many(tag_samples);
    for (tag_name, event_type, payload) in graph_events {
        anim.pending_tags.push(TrackTagNotification2D {
            track: 0,
            tag_name,
            event_type,
            payload,
        });
    }
}

fn resolve_montage_state(server: Option<&AssetServer>, id: AssetId) -> MontageAssetState2D {
    if id == AssetId::NIL {
        return MontageAssetState2D::Lost;
    }
    let Some(srv) = server else {
        return MontageAssetState2D::Lost;
    };
    let handle = srv.get_handle::<Montage2D>(id).unwrap_or_else(|| {
        if srv.has_catalog_entry(id) {
            srv.load::<Montage2D>(id)
        } else {
            Handle::new(id)
        }
    });
    if let Some(arc) = handle.get() {
        return MontageAssetState2D::Ready(arc);
    }
    if handle_is_lost(&handle, Some(srv)) {
        MontageAssetState2D::Lost
    } else {
        MontageAssetState2D::Loading
    }
}
