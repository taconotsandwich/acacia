//! Recursive entry-tree stepping, tag sampling, and timeline blending helpers
//! for [`super::mixer::TrackMixer2D`].

use std::collections::HashSet;

use acacia_animation_core::AnimationTagSample;
use acacia_core::AssetId;
use acacia_core::playback::{PlaybackContribution, PlaybackHandle, PlaybackResult};

use crate::skeleton::{Skeleton2D, SkeletonConstraintState2D, SkeletonPose2D};

use super::blend::{TimelineApplyParams, apply_clip_timelines};
use super::clip::{AnimationClip2D, PropertyId2D};
use super::deform::DeformState2D;
use super::entry::TrackEntry2D;
use super::mixer::TrackMixerApplyContext2D;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum TrackPlaybackOutcome2D {
    Result(PlaybackHandle, PlaybackResult),
    Contribution(PlaybackHandle, PlaybackContribution),
}

pub(super) fn reset_entry_step_markers<'a>(
    entry: &mut TrackEntry2D,
    resolve_clip: &impl Fn(AssetId) -> Option<&'a AnimationClip2D>,
) {
    if let Some(id) = entry.clip_id
        && let Some(clip) = resolve_clip(id)
    {
        entry.ensure_cursor_initialized(clip.duration());
    }
    entry.previous_cursor = entry.cursor;
    entry.just_completed = false;
    for prev in &mut entry.mixing_from {
        reset_entry_step_markers(prev, resolve_clip);
    }
}

pub(super) fn entry_clip_resolved<'a>(
    entry: &TrackEntry2D,
    resolve_clip: &impl Fn(AssetId) -> Option<&'a AnimationClip2D>,
) -> bool {
    entry.clip_id.is_none_or(|id| resolve_clip(id).is_some())
}

#[cfg(feature = "render")]
pub(super) fn entry_tree_has_resolvable_work(entry: &TrackEntry2D, is_resolved: &impl Fn(AssetId) -> bool) -> bool {
    let self_resolved = entry.clip_id.is_none_or(is_resolved);
    if self_resolved {
        return true;
    }
    entry
        .mixing_from
        .iter()
        .any(|prev| entry_tree_has_resolvable_work(prev, is_resolved))
}

pub(super) fn visit_entry_clip_ids(entry: &TrackEntry2D, visit: &mut impl FnMut(AssetId)) {
    if let Some(id) = entry.clip_id
        && id != AssetId::NIL
    {
        visit(id);
    }
    for prev in &entry.mixing_from {
        visit_entry_clip_ids(prev, visit);
    }
}

pub(super) fn advance_entry_tree<'a>(
    entry: &mut TrackEntry2D,
    dt: f32,
    resolve_clip: &impl Fn(AssetId) -> Option<&'a AnimationClip2D>,
    outcomes: &mut Vec<TrackPlaybackOutcome2D>,
) {
    if dt <= 0.0 {
        return;
    }

    for prev in &mut entry.mixing_from {
        advance_entry_tree(prev, dt, resolve_clip, outcomes);
    }

    if !entry_clip_resolved(entry, resolve_clip) {
        return;
    }

    let prev_elapsed = entry.track_elapsed;
    let scaled = dt * entry.time_scale;
    entry.track_elapsed += scaled;
    if entry.reverse {
        entry.cursor -= scaled;
    } else {
        entry.cursor += scaled;
    }

    if !entry.mixing_from.is_empty() {
        entry.mix_time += dt;
        if entry.mix_duration <= 0.0 || entry.mix_time >= entry.mix_duration {
            for prev in &entry.mixing_from {
                if prev.playback.is_valid() {
                    outcomes.push(TrackPlaybackOutcome2D::Contribution(
                        prev.playback,
                        PlaybackContribution::None,
                    ));
                }
            }
            entry.mixing_from.clear();
        }
    }

    if !entry.completed
        && let Some(id) = entry.clip_id
        && let Some(clip) = resolve_clip(id)
        && entry.loop_mode == acacia_animation_core::LoopMode::Once
    {
        let dur = clip.duration().max(0.0);
        if prev_elapsed < dur && entry.track_elapsed >= dur {
            entry.completed = true;
            entry.just_completed = true;
            if entry.playback.is_valid() {
                outcomes.push(TrackPlaybackOutcome2D::Result(
                    entry.playback,
                    PlaybackResult::Completed,
                ));
            }
        }
    }
}

pub(super) fn collect_tag_samples_recursive<'a>(
    entry: &TrackEntry2D,
    weight_above: f32,
    resolve_clip: &impl Fn(AssetId) -> Option<&'a AnimationClip2D>,
    out: &mut Vec<AnimationTagSample<'a>>,
) {
    let incoming_resolved = entry_clip_resolved(entry, resolve_clip);
    let mix = if incoming_resolved { entry.mix_factor() } else { 0.0 };
    let entry_weight = weight_above * entry.alpha;
    let outgoing_scale = (1.0 - mix).clamp(0.0, 1.0) * entry_weight;

    for prev in &entry.mixing_from {
        let prev_weight = outgoing_scale * prev.alpha;
        if prev_weight > prev.event_threshold
            && let Some(id) = prev.clip_id
            && let Some(clip) = resolve_clip(id)
            && !clip.tags().is_empty()
        {
            out.push(AnimationTagSample {
                tags: clip.tags(),
                previous_cursor: prev.previous_cursor,
                cursor: prev.cursor,
                duration: clip.duration(),
                loop_mode: prev.loop_mode,
                lands: true,
            });
        }
    }

    let incoming_weight = entry_weight * mix;
    if incoming_weight > entry.event_threshold
        && let Some(id) = entry.clip_id
        && let Some(clip) = resolve_clip(id)
        && !clip.tags().is_empty()
    {
        let finished_once =
            entry.loop_mode == acacia_animation_core::LoopMode::Once && entry.track_elapsed > clip.duration().max(0.0);
        out.push(AnimationTagSample {
            tags: clip.tags(),
            previous_cursor: entry.previous_cursor,
            cursor: entry.cursor,
            duration: clip.duration(),
            loop_mode: entry.loop_mode,
            lands: !finished_once,
        });
    }
}

#[allow(clippy::too_many_arguments)]
pub(super) fn apply_entry_tree<'a>(
    skeleton: &Skeleton2D,
    entry: &TrackEntry2D,
    parent_alpha: f32,
    allow_attachment: bool,
    allow_draw_order: bool,
    physics_count: u16,
    pose: &mut SkeletonPose2D,
    deform_state: &mut DeformState2D,
    constraint_state: &mut SkeletonConstraintState2D,
    touched: &mut HashSet<PropertyId2D>,
    incoming_props: &mut HashSet<PropertyId2D>,
    ctx: &TrackMixerApplyContext2D<'a>,
    resolve_clip: &impl Fn(AssetId) -> Option<&'a AnimationClip2D>,
) {
    let entry_alpha = parent_alpha * entry.alpha;
    if entry_alpha <= 0.0 {
        return;
    }

    let incoming_clip = entry.clip_id.and_then(resolve_clip);
    let mix = if entry.clip_id.is_some() && incoming_clip.is_none() {
        0.0
    } else {
        entry.mix_factor()
    };

    if !entry.mixing_from.is_empty() {
        incoming_props.clear();
        if !entry.hold_previous
            && let Some(clip) = incoming_clip
        {
            for tl in clip.timelines() {
                tl.for_each_property_id(physics_count, |p| {
                    incoming_props.insert(p);
                });
            }
        }

        let prev_allow_att = allow_attachment && mix <= entry.mix_attachment_threshold;
        let prev_allow_draw = allow_draw_order && mix <= entry.mix_draw_order_threshold;
        let unkeyed_scale = if entry.hold_previous {
            1.0
        } else {
            (1.0 - mix).clamp(0.0, 1.0)
        };

        for prev in &entry.mixing_from {
            let Some(prev_id) = prev.clip_id else {
                continue;
            };
            let Some(prev_clip) = resolve_clip(prev_id) else {
                continue;
            };
            let full_alpha = entry_alpha * prev.alpha;
            if full_alpha <= 0.0 {
                continue;
            }
            let params = TimelineApplyParams {
                time: prev.sampled_time(prev_clip.duration()),
                prev_raw_cursor: prev.previous_cursor,
                raw_cursor: prev.cursor,
                cursor_moved: prev.previous_cursor != prev.cursor,
                loop_mode: prev.loop_mode,
                requested_blend: entry.mix_blend,
                full_alpha,
                unkeyed_alpha: full_alpha * unkeyed_scale,
                incoming_properties: (!entry.hold_previous).then_some(&*incoming_props),
                shortest_rotation: prev.shortest_rotation,
                bone_mask: prev.bone_mask.as_ref().or(entry.bone_mask.as_ref()),
                allow_attachment: prev_allow_att,
                allow_draw_order: prev_allow_draw,
                active_skin: ctx.skin,
                runtime_skin: ctx.runtime_skin,
            };
            apply_clip_timelines(
                skeleton,
                prev_clip,
                pose,
                deform_state,
                constraint_state,
                touched,
                &params,
            );
        }
    }

    if let Some(clip) = incoming_clip {
        let to_alpha = entry_alpha * mix;
        if to_alpha > 0.0 {
            let params = TimelineApplyParams {
                time: entry.sampled_time(clip.duration()),
                prev_raw_cursor: entry.previous_cursor,
                raw_cursor: entry.cursor,
                cursor_moved: entry.previous_cursor != entry.cursor,
                loop_mode: entry.loop_mode,
                requested_blend: entry.mix_blend,
                full_alpha: to_alpha,
                unkeyed_alpha: to_alpha,
                incoming_properties: None,
                shortest_rotation: entry.shortest_rotation,
                bone_mask: entry.bone_mask.as_ref(),
                allow_attachment: allow_attachment
                    && (entry.mixing_from.is_empty() || mix > entry.mix_attachment_threshold),
                allow_draw_order: allow_draw_order
                    && (entry.mixing_from.is_empty() || mix > entry.mix_draw_order_threshold),
                active_skin: ctx.skin,
                runtime_skin: ctx.runtime_skin,
            };
            apply_clip_timelines(skeleton, clip, pose, deform_state, constraint_state, touched, &params);
        }
    }
}
