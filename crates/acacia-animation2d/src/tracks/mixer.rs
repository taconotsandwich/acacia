//! Multi-track 2D skeletal animation mixer (`TrackMixer2D`): crossfade chains,
//! `(from, to)` `AnimationFade` table, follow-on queue, `hold_previous`,
//! `BoneMask` partial-body layering, `ActiveTagTracker` events, and world-pose
//! constraint evaluation with live `DeformState2D` FFD lookup.

use std::collections::{BTreeMap, HashSet, VecDeque};

use acacia_animation_core::{ActiveTagTracker, AnimationFade, TagEventType, TagPayload};
use acacia_core::AssetId;
use acacia_core::playback::{
    PlaybackContribution, PlaybackHandle, PlaybackOwner, PlaybackResult, PlaybackStop, PlaybackTable,
};

use crate::skeleton::{
    RuntimeSkinData2D, Skeleton2D, SkeletonConstraintContext2D, SkeletonConstraintState2D, SkeletonPose2D, Skin2D,
    evaluate_pose_with_constraints,
};

use super::clip::{AnimationClip2D, PropertyId2D};
use super::deform::DeformState2D;
use super::entry::{
    MAX_MIX_TABLE_ENTRIES_2D, MAX_MIXING_FROM_PER_TRACK_2D, MAX_TRACK_QUEUE_2D, MAX_TRACKS_2D, QueuedTrackEntry2D,
    TrackEntry2D, TrackMixerError2D, TrackMixerSnapshot2D, TrackPlayOptions2D, TrackSlotSnapshot2D,
    validate_animation_fade,
};
use super::mixer_eval::{
    TrackPlaybackOutcome2D, advance_entry_tree, apply_entry_tree, collect_tag_samples_recursive, entry_clip_resolved,
    reset_entry_step_markers, visit_entry_clip_ids,
};

/// Tag event emitted by [`TrackMixer2D`] for one track during an evaluation step.
#[derive(Debug, Clone, PartialEq)]
pub struct TrackTagNotification2D {
    pub track: usize,
    pub tag_name: String,
    pub event_type: TagEventType,
    pub payload: TagPayload,
}

#[derive(Debug, Clone, Default)]
struct TrackSlot2D {
    current: Option<TrackEntry2D>,
    queue: VecDeque<QueuedTrackEntry2D>,
    tag_tracker: ActiveTagTracker,
}

/// Caller-supplied inputs for one [`TrackMixer2D::step_and_apply`] evaluation.
pub struct TrackMixerApplyContext2D<'a> {
    pub skin: Option<&'a Skin2D>,
    pub runtime_skin: Option<&'a RuntimeSkinData2D>,
    /// Elapsed unscaled step seconds (`0.0` for static pose evaluation / scrubbing).
    pub delta_seconds: f32,
}

impl Default for TrackMixerApplyContext2D<'_> {
    fn default() -> Self {
        Self {
            skin: None,
            runtime_skin: None,
            delta_seconds: 0.0,
        }
    }
}

/// Engine-internal multi-track 2D skeletal animation state machine and pose blender.
#[derive(Debug, Clone)]
pub struct TrackMixer2D {
    speed: f32,
    default_fade: AnimationFade,
    mix_table: BTreeMap<(uuid::Uuid, uuid::Uuid), AnimationFade>,
    tracks: Vec<TrackSlot2D>,
    outcomes_scratch: Vec<TrackPlaybackOutcome2D>,
    touched_scratch: HashSet<PropertyId2D>,
    incoming_props_scratch: HashSet<PropertyId2D>,
}

impl Default for TrackMixer2D {
    fn default() -> Self {
        Self::new()
    }
}

impl TrackMixer2D {
    pub fn new() -> Self {
        Self {
            speed: 1.0,
            default_fade: AnimationFade::default(),
            mix_table: BTreeMap::new(),
            tracks: Vec::new(),
            outcomes_scratch: Vec::new(),
            touched_scratch: HashSet::new(),
            incoming_props_scratch: HashSet::new(),
        }
    }

    pub fn drain_playback_outcomes(&mut self, playbacks: &mut PlaybackTable) {
        for outcome in self.outcomes_scratch.drain(..) {
            match outcome {
                TrackPlaybackOutcome2D::Result(handle, result) => {
                    playbacks.finish(handle, result);
                }
                TrackPlaybackOutcome2D::Contribution(handle, contribution) => {
                    playbacks.set_contribution(handle, contribution);
                }
            }
        }
    }

    fn record_result(&mut self, handle: PlaybackHandle, result: PlaybackResult) {
        if handle.is_valid() {
            self.outcomes_scratch
                .push(TrackPlaybackOutcome2D::Result(handle, result));
        }
    }

    fn record_contribution(&mut self, handle: PlaybackHandle, contribution: PlaybackContribution) {
        if handle.is_valid() {
            self.outcomes_scratch
                .push(TrackPlaybackOutcome2D::Contribution(handle, contribution));
        }
    }

    fn cancel_queue_from(&mut self, track: usize, from: usize) {
        if let Some(slot) = self.tracks.get_mut(track)
            && from < slot.queue.len()
        {
            let cancelled: Vec<PlaybackHandle> = slot.queue.drain(from..).map(|q| q.playback).collect();
            for handle in cancelled {
                self.record_result(handle, PlaybackResult::Cancelled);
                self.record_contribution(handle, PlaybackContribution::None);
            }
        }
    }

    pub fn speed(&self) -> f32 {
        self.speed
    }

    pub fn set_speed(&mut self, speed: f32) -> Result<(), TrackMixerError2D> {
        if !speed.is_finite() || speed < 0.0 {
            return Err(TrackMixerError2D::InvalidParameter(
                "mixer speed must be finite and >= 0",
            ));
        }
        self.speed = speed;
        Ok(())
    }

    pub fn default_fade(&self) -> AnimationFade {
        self.default_fade
    }

    pub fn set_default_fade(&mut self, fade: AnimationFade) -> Result<(), TrackMixerError2D> {
        validate_animation_fade(fade)?;
        self.default_fade = fade;
        Ok(())
    }

    /// Registers a directed `(from_clip, to_clip)` crossfade duration and easing curve.
    pub fn set_mix(&mut self, from: AssetId, to: AssetId, fade: AnimationFade) -> Result<(), TrackMixerError2D> {
        if from == AssetId::NIL || to == AssetId::NIL {
            return Err(TrackMixerError2D::NilClipId);
        }
        validate_animation_fade(fade)?;
        let key = (from.value(), to.value());
        if !self.mix_table.contains_key(&key) && self.mix_table.len() >= MAX_MIX_TABLE_ENTRIES_2D {
            return Err(TrackMixerError2D::MixTableFull(MAX_MIX_TABLE_ENTRIES_2D));
        }
        self.mix_table.insert(key, fade);
        Ok(())
    }

    pub fn mix_for(&self, from: Option<AssetId>, to: Option<AssetId>) -> AnimationFade {
        if let (Some(f), Some(t)) = (from, to)
            && let Some(&fade) = self.mix_table.get(&(f.value(), t.value()))
        {
            return fade;
        }
        self.default_fade
    }

    pub fn track_count(&self) -> usize {
        self.tracks.len()
    }

    pub fn active_track_count(&self) -> usize {
        self.tracks.iter().filter(|t| t.current.is_some()).count()
    }

    pub fn track(&self, track: usize) -> Option<&TrackEntry2D> {
        self.tracks.get(track)?.current.as_ref()
    }

    pub fn track_mut(&mut self, track: usize) -> Option<&mut TrackEntry2D> {
        self.tracks.get_mut(track)?.current.as_mut()
    }

    pub fn queued_count(&self, track: usize) -> usize {
        self.tracks.get(track).map_or(0, |t| t.queue.len())
    }

    /// Returns `true` if `tag_name` is currently active on any track's tag tracker.
    pub fn is_tag_active(&self, tag_name: &str) -> bool {
        self.tracks.iter().any(|slot| slot.tag_tracker.is_active(tag_name))
    }

    #[cfg(feature = "render")]
    pub(crate) fn has_any_entries_or_tags(&self) -> bool {
        self.tracks.iter().any(|slot| {
            slot.current.is_some()
                || !slot.queue.is_empty()
                || !acacia_animation_core::engine::active_tag_tracker_tags(&slot.tag_tracker).is_empty()
        })
    }

    pub(crate) fn for_each_clip_ref(&self, mut visit: impl FnMut(AssetId)) {
        for slot in &self.tracks {
            if let Some(cur) = &slot.current {
                visit_entry_clip_ids(cur, &mut visit);
            }
            for queued in &slot.queue {
                if let Some(id) = queued.clip_id
                    && id != AssetId::NIL
                {
                    visit(id);
                }
            }
        }
    }

    #[cfg(feature = "render")]
    pub(crate) fn has_resolvable_step_work(&self, is_resolved: impl Fn(AssetId) -> bool) -> bool {
        self.tracks.iter().any(|slot| {
            slot.current
                .as_ref()
                .is_some_and(|cur| super::mixer_eval::entry_tree_has_resolvable_work(cur, &is_resolved))
        })
    }

    /// Replaces the current entry on `track` with `clip_id`, clearing any pending
    /// follow-on queue on that track and pushing the previous active entry into
    /// `mixing_from` when the resolved crossfade duration is positive.
    pub fn set_animation(
        &mut self,
        track: usize,
        clip_id: AssetId,
        options: TrackPlayOptions2D,
    ) -> Result<&mut TrackEntry2D, TrackMixerError2D> {
        if clip_id == AssetId::NIL {
            return Err(TrackMixerError2D::NilClipId);
        }
        options.validate()?;
        self.ensure_track_slot(track)?;
        self.cancel_queue_from(track, 0);
        Ok(self.install_entry_on_slot(track, Some(clip_id), options, PlaybackResult::Interrupted))
    }

    /// Crossfades `track` to an `<empty>` animation over `fade`, smoothly fading out
    /// all properties driven by `track` back to lower tracks or the setup pose.
    pub fn set_empty_animation(
        &mut self,
        track: usize,
        fade: AnimationFade,
    ) -> Result<&mut TrackEntry2D, TrackMixerError2D> {
        validate_animation_fade(fade)?;
        self.ensure_track_slot(track)?;
        self.cancel_queue_from(track, 0);
        let options = TrackPlayOptions2D::default().with_fade(fade);
        Ok(self.install_entry_on_slot(track, None, options, PlaybackResult::Interrupted))
    }

    /// Crossfades every currently occupied track to an `<empty>` animation over `fade`.
    pub fn set_empty_animations(&mut self, fade: AnimationFade) -> Result<(), TrackMixerError2D> {
        validate_animation_fade(fade)?;
        for track in 0..self.tracks.len() {
            if self.tracks[track].current.is_some() {
                self.cancel_queue_from(track, 0);
                let options = TrackPlayOptions2D::default().with_fade(fade);
                self.install_entry_on_slot(track, None, options, PlaybackResult::Interrupted);
            }
        }
        Ok(())
    }

    /// Appends `clip_id` to `track`'s follow-on queue (or installs it immediately when
    /// `track` has no active entry). `delay = None` transitions at `(duration - fade).max(0.0)`.
    pub fn queue_animation(
        &mut self,
        track: usize,
        clip_id: AssetId,
        delay: Option<f32>,
        options: TrackPlayOptions2D,
    ) -> Result<(), TrackMixerError2D> {
        if clip_id == AssetId::NIL {
            return Err(TrackMixerError2D::NilClipId);
        }
        if let Some(d) = delay
            && (!d.is_finite() || d < 0.0)
        {
            return Err(TrackMixerError2D::InvalidParameter(
                "queue delay must be finite and >= 0",
            ));
        }
        options.validate()?;
        self.ensure_track_slot(track)?;
        if self.tracks[track].current.is_none() {
            self.install_entry_on_slot(track, Some(clip_id), options, PlaybackResult::Interrupted);
            return Ok(());
        }
        if self.tracks[track].queue.len() >= MAX_TRACK_QUEUE_2D {
            return Err(TrackMixerError2D::QueueFull {
                track,
                max: MAX_TRACK_QUEUE_2D,
            });
        }
        self.tracks[track]
            .queue
            .push_back(QueuedTrackEntry2D::from_options(Some(clip_id), delay, options));
        Ok(())
    }

    /// Returns the track index currently holding `handle` (either as its active
    /// entry or in its follow-on queue), or `None` if not present.
    pub fn track_for_playback(&self, handle: PlaybackHandle) -> Option<usize> {
        if !handle.is_valid() {
            return None;
        }
        for (track_idx, slot) in self.tracks.iter().enumerate() {
            if slot.current.as_ref().is_some_and(|entry| entry.playback == handle)
                || slot.queue.iter().any(|queued| queued.playback == handle)
            {
                return Some(track_idx);
            }
        }
        None
    }

    /// Appends an `<empty>` fade-out entry to `track`'s follow-on queue.
    pub fn queue_empty_animation(
        &mut self,
        track: usize,
        fade: AnimationFade,
        delay: Option<f32>,
    ) -> Result<(), TrackMixerError2D> {
        self.queue_empty_animation_owned(track, fade, delay, PlaybackOwner::default(), PlaybackHandle::INVALID)
    }

    /// Appends a tracked `<empty>` fade-out entry to `track`'s follow-on queue.
    pub fn queue_empty_animation_owned(
        &mut self,
        track: usize,
        fade: AnimationFade,
        delay: Option<f32>,
        owner: PlaybackOwner,
        playback: PlaybackHandle,
    ) -> Result<(), TrackMixerError2D> {
        validate_animation_fade(fade)?;
        if let Some(d) = delay
            && (!d.is_finite() || d < 0.0)
        {
            return Err(TrackMixerError2D::InvalidParameter(
                "queue delay must be finite and >= 0",
            ));
        }
        self.ensure_track_slot(track)?;
        let options = TrackPlayOptions2D::default()
            .with_fade(fade)
            .with_owner(owner)
            .with_playback(playback);
        if self.tracks[track].current.is_none() {
            self.install_entry_on_slot(track, None, options, PlaybackResult::Interrupted);
            return Ok(());
        }
        if self.tracks[track].queue.len() >= MAX_TRACK_QUEUE_2D {
            return Err(TrackMixerError2D::QueueFull {
                track,
                max: MAX_TRACK_QUEUE_2D,
            });
        }
        self.tracks[track]
            .queue
            .push_back(QueuedTrackEntry2D::from_options(None, delay, options));
        Ok(())
    }

    /// Immediately clears `track` and force-exits any active range tags on that track.
    pub fn clear_track(&mut self, track: usize) -> Vec<TrackTagNotification2D> {
        self.clear_track_with_result(track, PlaybackResult::Cancelled)
    }

    /// Immediately clears `track`, recording `active_result` on any running owned
    /// playback on `track` and cancelling queued follow-ons.
    pub fn clear_track_with_result(
        &mut self,
        track: usize,
        active_result: PlaybackResult,
    ) -> Vec<TrackTagNotification2D> {
        let mut out = Vec::new();
        if track >= self.tracks.len() {
            return out;
        }
        self.cancel_queue_from(track, 0);
        if let Some(outgoing) = self.tracks[track].current.take() {
            self.record_result(outgoing.playback, active_result);
            self.record_contribution(outgoing.playback, PlaybackContribution::None);
            for prev in outgoing.mixing_from {
                self.record_contribution(prev.playback, PlaybackContribution::None);
            }
        }
        for (tag_name, payload) in self.tracks[track].tag_tracker.force_exit_all() {
            out.push(TrackTagNotification2D {
                track,
                tag_name,
                event_type: TagEventType::Exit,
                payload,
            });
        }
        out
    }

    /// Immediately clears all tracks and returns all force-exited active range tags.
    pub fn clear_tracks(&mut self) -> Vec<TrackTagNotification2D> {
        let mut out = Vec::new();
        for track in 0..self.tracks.len() {
            out.extend(self.clear_track(track));
        }
        out
    }

    /// Stops a running or queued owned playback identified by `handle`, cancelling
    /// any follow-ons chained after it.
    pub fn stop_playback(&mut self, handle: PlaybackHandle, stop: PlaybackStop) -> Vec<TrackTagNotification2D> {
        if !handle.is_valid() {
            return Vec::new();
        }
        for track in 0..self.tracks.len() {
            if self.tracks[track]
                .current
                .as_ref()
                .is_some_and(|entry| entry.playback == handle)
            {
                self.cancel_queue_from(track, 0);
                if stop == PlaybackStop::BlendOut && self.default_fade.seconds > 0.0 {
                    let options = TrackPlayOptions2D::default().with_fade(self.default_fade);
                    self.install_entry_on_slot(track, None, options, PlaybackResult::Cancelled);
                    return Vec::new();
                }
                return self.clear_track_with_result(track, PlaybackResult::Cancelled);
            }
            if let Some(idx) = self.tracks[track].queue.iter().position(|q| q.playback == handle) {
                self.cancel_queue_from(track, idx);
                return Vec::new();
            }
        }
        Vec::new()
    }

    /// Clears active or queued entries owned by `owner`, fading active entries out over
    /// `fade` when `fade.seconds > 0.0` or hard-clearing them when `fade.seconds <= 0.0`.
    pub fn clear_owned(&mut self, owner: PlaybackOwner, fade: AnimationFade) -> Vec<TrackTagNotification2D> {
        if owner == PlaybackOwner::default() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for track in 0..self.tracks.len() {
            if let Some(idx) = self.tracks[track].queue.iter().position(|q| q.owner == owner) {
                self.cancel_queue_from(track, idx);
            }
            let matches_current = self.tracks[track].current.as_ref().is_some_and(|e| e.owner == owner);
            if matches_current {
                self.cancel_queue_from(track, 0);
                if fade.seconds > 0.0 && fade.seconds.is_finite() {
                    let options = TrackPlayOptions2D::default().with_fade(fade);
                    self.install_entry_on_slot(track, None, options, PlaybackResult::Cancelled);
                } else {
                    out.extend(self.clear_track_with_result(track, PlaybackResult::Cancelled));
                }
            }
        }
        out
    }

    /// Terminates any active or queued track entry referencing `failed_clip_id` with
    /// [`PlaybackResult::TargetLost`] and cancels follow-ons chained after it.
    pub fn fail_missing_clip(&mut self, failed_clip_id: AssetId) -> Vec<TrackTagNotification2D> {
        let mut out = Vec::new();
        for track in 0..self.tracks.len() {
            if self.tracks[track]
                .current
                .as_ref()
                .is_some_and(|entry| entry.clip_id == Some(failed_clip_id))
            {
                out.extend(self.clear_track_with_result(track, PlaybackResult::TargetLost));
                continue;
            }
            if let Some(idx) = self.tracks[track]
                .queue
                .iter()
                .position(|q| q.clip_id == Some(failed_clip_id))
            {
                let lost = self.tracks[track].queue.remove(idx).expect("checked index");
                self.record_result(lost.playback, PlaybackResult::TargetLost);
                self.record_contribution(lost.playback, PlaybackContribution::None);
                self.cancel_queue_from(track, idx);
            }
        }
        out
    }

    /// Populates `out` with the sorted, deduplicated list of every non-nil
    /// [`AssetId`] referenced by active, crossfading, or queued track entries,
    /// reusing `out`'s existing heap capacity.
    pub fn collect_referenced_clip_ids_into(&self, out: &mut Vec<AssetId>) {
        out.clear();
        self.for_each_clip_ref(|id| {
            if !out.contains(&id) {
                out.push(id);
            }
        });
        out.sort_unstable_by_key(AssetId::value);
    }

    /// Sorted, deduplicated list of every non-nil [`AssetId`] referenced by active,
    /// crossfading, or queued track entries.
    pub fn referenced_clip_ids(&self) -> Vec<AssetId> {
        let mut out = Vec::new();
        self.collect_referenced_clip_ids_into(&mut out);
        out
    }

    /// Captures a deterministic snapshot of all track cursors, crossfade chains,
    /// follow-on queues, transition fades, and active tag trackers.
    pub fn capture_snapshot(&self) -> TrackMixerSnapshot2D {
        TrackMixerSnapshot2D {
            speed: self.speed,
            default_fade: self.default_fade.into(),
            mix_table: self.mix_table.iter().map(|(&k, &v)| (k, v.into())).collect(),
            tracks: self
                .tracks
                .iter()
                .map(|slot| TrackSlotSnapshot2D {
                    current: slot.current.clone(),
                    queue: slot.queue.iter().cloned().collect(),
                    tag_tracker: slot.tag_tracker.clone(),
                })
                .collect(),
        }
    }

    /// Restores a snapshot previously captured by [`Self::capture_snapshot`].
    pub fn restore_snapshot(&mut self, snapshot: TrackMixerSnapshot2D) -> Result<(), TrackMixerError2D> {
        if !snapshot.speed.is_finite() || snapshot.speed < 0.0 {
            return Err(TrackMixerError2D::InvalidParameter(
                "snapshot speed must be finite >= 0",
            ));
        }
        let default_fade: AnimationFade = snapshot.default_fade.into();
        validate_animation_fade(default_fade)?;
        if snapshot.mix_table.len() > MAX_MIX_TABLE_ENTRIES_2D {
            return Err(TrackMixerError2D::MixTableFull(MAX_MIX_TABLE_ENTRIES_2D));
        }
        let mut mix_table = BTreeMap::new();
        for (pair, snap_fade) in snapshot.mix_table {
            let fade: AnimationFade = snap_fade.into();
            validate_animation_fade(fade)?;
            mix_table.insert(pair, fade);
        }
        if snapshot.tracks.len() > MAX_TRACKS_2D {
            return Err(TrackMixerError2D::TrackOutOfBounds {
                track: snapshot.tracks.len(),
                max: MAX_TRACKS_2D,
            });
        }
        self.speed = snapshot.speed;
        self.default_fade = default_fade;
        self.mix_table = mix_table;
        self.tracks = snapshot
            .tracks
            .into_iter()
            .map(|s| TrackSlot2D {
                current: s.current,
                queue: s.queue.into_iter().collect(),
                tag_tracker: s.tag_tracker,
            })
            .collect();
        Ok(())
    }

    /// Resets `pose`, `deform_state`, and `constraint_state` overrides to `skeleton`'s
    /// setup state, advances all tracks by `ctx.delta_seconds * self.speed`, blends tracks
    /// in ascending order, and returns emitted tag notifications without evaluating
    /// world transforms/constraints yet (so callers can apply persistent script overrides
    /// before calling [`evaluate_pose_with_constraints`]).
    pub fn step_without_constraints<'a>(
        &mut self,
        skeleton: &Skeleton2D,
        pose: &mut SkeletonPose2D,
        deform_state: &mut DeformState2D,
        constraint_state: &mut SkeletonConstraintState2D,
        ctx: &TrackMixerApplyContext2D<'a>,
        resolve_clip: impl Fn(AssetId) -> Option<&'a AnimationClip2D>,
    ) -> Vec<TrackTagNotification2D> {
        pose.reset_to_setup_pose(skeleton);
        pose.refresh_skin_activity(skeleton, ctx.skin, ctx.runtime_skin);
        self.step_onto_without_constraints(skeleton, pose, deform_state, constraint_state, ctx, resolve_clip)
    }

    /// Resets `pose`, `deform_state`, and `constraint_state` overrides to `skeleton`'s
    /// setup state, advances all tracks by `ctx.delta_seconds * self.speed`, blends tracks
    /// in ascending order, evaluates world transforms + constraints (with live FFD lookup),
    /// and returns emitted tag notifications.
    pub fn step_and_apply<'a>(
        &mut self,
        skeleton: &Skeleton2D,
        pose: &mut SkeletonPose2D,
        deform_state: &mut DeformState2D,
        constraint_state: &mut SkeletonConstraintState2D,
        ctx: &TrackMixerApplyContext2D<'a>,
        resolve_clip: impl Fn(AssetId) -> Option<&'a AnimationClip2D>,
    ) -> Vec<TrackTagNotification2D> {
        pose.reset_to_setup_pose(skeleton);
        pose.refresh_skin_activity(skeleton, ctx.skin, ctx.runtime_skin);
        self.step_and_apply_onto(skeleton, pose, deform_state, constraint_state, ctx, resolve_clip)
    }

    /// Same as [`Self::step_and_apply`], except `pose` is NOT reset to setup pose beforehand
    /// so caller-authored procedural bone poses are preserved beneath `TrackMixBlend::Replace`
    /// and `TrackMixBlend::Add` tracks.
    pub fn step_and_apply_onto<'a>(
        &mut self,
        skeleton: &Skeleton2D,
        pose: &mut SkeletonPose2D,
        deform_state: &mut DeformState2D,
        constraint_state: &mut SkeletonConstraintState2D,
        ctx: &TrackMixerApplyContext2D<'a>,
        resolve_clip: impl Fn(AssetId) -> Option<&'a AnimationClip2D>,
    ) -> Vec<TrackTagNotification2D> {
        let notifications =
            self.step_onto_without_constraints(skeleton, pose, deform_state, constraint_state, ctx, resolve_clip);
        let ffd_lookup = |slot: u16, attachment: &str| deform_state.offsets(slot, attachment);
        let constraint_ctx = SkeletonConstraintContext2D {
            skin: ctx.skin,
            runtime_skin: ctx.runtime_skin,
            delta_seconds: if ctx.delta_seconds.is_finite() && ctx.delta_seconds > 0.0 {
                ctx.delta_seconds
            } else {
                0.0
            },
            ffd_lookup: Some(&ffd_lookup),
        };
        evaluate_pose_with_constraints(skeleton, pose, constraint_state, &constraint_ctx);
        notifications
    }

    /// Layers active imperative tracks onto an already-evaluated pose (such as
    /// one produced by [`crate::graph::AnimationGraph2D`]) without resetting
    /// `pose`, `deform_state`, or `constraint_state` overrides.
    #[cfg(feature = "render")]
    pub(crate) fn step_layer_onto_without_constraints<'a>(
        &mut self,
        skeleton: &Skeleton2D,
        pose: &mut SkeletonPose2D,
        deform_state: &mut DeformState2D,
        constraint_state: &mut SkeletonConstraintState2D,
        ctx: &TrackMixerApplyContext2D<'a>,
        resolve_clip: impl Fn(AssetId) -> Option<&'a AnimationClip2D>,
    ) -> Vec<TrackTagNotification2D> {
        self.step_onto_inner(skeleton, pose, deform_state, constraint_state, ctx, resolve_clip, false)
    }

    fn step_onto_without_constraints<'a>(
        &mut self,
        skeleton: &Skeleton2D,
        pose: &mut SkeletonPose2D,
        deform_state: &mut DeformState2D,
        constraint_state: &mut SkeletonConstraintState2D,
        ctx: &TrackMixerApplyContext2D<'a>,
        resolve_clip: impl Fn(AssetId) -> Option<&'a AnimationClip2D>,
    ) -> Vec<TrackTagNotification2D> {
        self.step_onto_inner(skeleton, pose, deform_state, constraint_state, ctx, resolve_clip, true)
    }

    #[allow(clippy::too_many_arguments)]
    fn step_onto_inner<'a>(
        &mut self,
        skeleton: &Skeleton2D,
        pose: &mut SkeletonPose2D,
        deform_state: &mut DeformState2D,
        constraint_state: &mut SkeletonConstraintState2D,
        ctx: &TrackMixerApplyContext2D<'a>,
        resolve_clip: impl Fn(AssetId) -> Option<&'a AnimationClip2D>,
        reset_deform_and_constraints: bool,
    ) -> Vec<TrackTagNotification2D> {
        let dt = if ctx.delta_seconds.is_finite() && ctx.delta_seconds > 0.0 {
            ctx.delta_seconds * self.speed
        } else {
            0.0
        };

        if reset_deform_and_constraints {
            deform_state.reset();
            constraint_state.reset_overrides();
        }
        self.touched_scratch.clear();

        let mut notifications = Vec::new();
        let physics_count = skeleton.physics_constraints().len() as u16;

        for track_idx in 0..self.tracks.len() {
            self.advance_track_slot(track_idx, dt, &resolve_clip);
            notifications.extend(self.collect_track_tags(track_idx, &resolve_clip));

            let Some(current) = self.tracks[track_idx].current.take() else {
                continue;
            };
            apply_entry_tree(
                skeleton,
                &current,
                1.0,
                true,
                true,
                physics_count,
                pose,
                deform_state,
                constraint_state,
                &mut self.touched_scratch,
                &mut self.incoming_props_scratch,
                ctx,
                &resolve_clip,
            );

            let prune_empty =
                current.is_empty_animation() && current.is_complete(0.0) && self.tracks[track_idx].queue.is_empty();
            if prune_empty {
                self.record_contribution(current.playback, PlaybackContribution::None);
                for prev in current.mixing_from {
                    self.record_contribution(prev.playback, PlaybackContribution::None);
                }
            } else {
                self.tracks[track_idx].current = Some(current);
            }
        }

        notifications
    }

    fn ensure_track_slot(&mut self, track: usize) -> Result<(), TrackMixerError2D> {
        if track >= MAX_TRACKS_2D {
            return Err(TrackMixerError2D::TrackOutOfBounds {
                track,
                max: MAX_TRACKS_2D,
            });
        }
        if self.tracks.len() <= track {
            self.tracks.resize_with(track + 1, TrackSlot2D::default);
        }
        Ok(())
    }

    fn install_entry_on_slot(
        &mut self,
        track: usize,
        clip_id: Option<AssetId>,
        options: TrackPlayOptions2D,
        prev_result: PlaybackResult,
    ) -> &mut TrackEntry2D {
        let prev_clip = self.tracks[track].current.as_ref().and_then(TrackEntry2D::clip_id);
        let resolved_fade = options.fade.unwrap_or_else(|| self.mix_for(prev_clip, clip_id));

        let mut next = TrackEntry2D::new(clip_id, options, resolved_fade);
        if resolved_fade.seconds > 0.0
            && let Some(mut outgoing) = self.tracks[track].current.take()
        {
            self.record_result(outgoing.playback, prev_result);
            self.record_contribution(outgoing.playback, PlaybackContribution::Outgoing);
            // Flatten outgoing chain into bounded `next.mixing_from` in oldest-to-newest order.
            let mut chain = std::mem::take(&mut outgoing.mixing_from);
            chain.push(outgoing);
            if chain.len() > MAX_MIXING_FROM_PER_TRACK_2D {
                let drop_count = chain.len() - MAX_MIXING_FROM_PER_TRACK_2D;
                let evicted: Vec<PlaybackHandle> = chain.drain(0..drop_count).map(|e| e.playback).collect();
                for handle in evicted {
                    self.record_contribution(handle, PlaybackContribution::None);
                }
            }
            next.mixing_from = chain;
        } else if let Some(outgoing) = self.tracks[track].current.take() {
            self.record_result(outgoing.playback, prev_result);
            self.record_contribution(outgoing.playback, PlaybackContribution::None);
            for prev in outgoing.mixing_from {
                self.record_contribution(prev.playback, PlaybackContribution::None);
            }
        }
        self.record_contribution(next.playback, PlaybackContribution::Active);
        self.tracks[track].current = Some(next);
        self.tracks[track]
            .current
            .as_mut()
            .expect("track entry installed above")
    }

    fn advance_track_slot<'a>(
        &mut self,
        track: usize,
        mut remaining_dt: f32,
        resolve_clip: &impl Fn(AssetId) -> Option<&'a AnimationClip2D>,
    ) {
        if let Some(cur) = self.tracks[track].current.as_mut() {
            reset_entry_step_markers(cur, resolve_clip);
        }

        for _ in 0..=MAX_TRACK_QUEUE_2D {
            let Some(cur) = self.tracks[track].current.as_ref() else {
                break;
            };
            if !entry_clip_resolved(cur, resolve_clip) {
                if let Some(active) = self.tracks[track].current.as_mut() {
                    advance_entry_tree(active, remaining_dt, resolve_clip, &mut self.outcomes_scratch);
                }
                break;
            }
            let cur_clip_id = cur.clip_id;
            let cur_time_scale = cur.time_scale;
            let elapsed_now = cur.track_elapsed;
            let cur_duration = cur_clip_id
                .and_then(resolve_clip)
                .map_or(0.0, AnimationClip2D::duration);

            if let Some(front) = self.tracks[track].queue.front() {
                let fade = front
                    .fade_seconds
                    .map(|seconds| AnimationFade {
                        seconds,
                        curve: front.fade_curve,
                    })
                    .unwrap_or_else(|| self.mix_for(cur_clip_id, front.clip_id));
                let trigger_time = front.delay.unwrap_or_else(|| (cur_duration - fade.seconds).max(0.0));
                let rest_clip = (trigger_time - elapsed_now).max(0.0);

                let real_step_to_switch = if rest_clip <= 0.0 {
                    Some(0.0)
                } else if cur_time_scale > 0.0 {
                    let real_needed = rest_clip / cur_time_scale;
                    (remaining_dt >= real_needed).then_some(real_needed)
                } else {
                    None
                };

                if let Some(real_before_switch) = real_step_to_switch {
                    if real_before_switch > 0.0
                        && let Some(active) = self.tracks[track].current.as_mut()
                    {
                        advance_entry_tree(active, real_before_switch, resolve_clip, &mut self.outcomes_scratch);
                    }
                    remaining_dt = (remaining_dt - real_before_switch).max(0.0);
                    let queued = self.tracks[track].queue.pop_front().expect("checked front");
                    let next_clip = queued.clip_id;
                    let next_opts = queued.into_options().with_fade(fade);
                    let installed = self.install_entry_on_slot(track, next_clip, next_opts, PlaybackResult::Completed);
                    if let Some(id) = installed.clip_id
                        && let Some(clip) = resolve_clip(id)
                    {
                        installed.ensure_cursor_initialized(clip.duration());
                    }
                    continue;
                }
            }

            if let Some(active) = self.tracks[track].current.as_mut() {
                advance_entry_tree(active, remaining_dt, resolve_clip, &mut self.outcomes_scratch);
                if let Some(id) = active.clip_id
                    && let Some(clip) = resolve_clip(id)
                    && active.loop_mode == acacia_animation_core::LoopMode::Once
                    && clip.duration() <= 0.0
                    && !active.completed
                {
                    active.completed = true;
                    active.just_completed = true;
                    if active.playback.is_valid() {
                        self.outcomes_scratch.push(TrackPlaybackOutcome2D::Result(
                            active.playback,
                            PlaybackResult::Completed,
                        ));
                    }
                }
            }
            break;
        }
    }

    fn collect_track_tags<'a>(
        &mut self,
        track: usize,
        resolve_clip: &impl Fn(AssetId) -> Option<&'a AnimationClip2D>,
    ) -> Vec<TrackTagNotification2D> {
        let slot = &mut self.tracks[track];
        let Some(current) = slot.current.as_ref() else {
            return Vec::new();
        };

        let mut samples = Vec::new();
        collect_tag_samples_recursive(current, 1.0, resolve_clip, &mut samples);
        slot.tag_tracker
            .update_many(samples)
            .into_iter()
            .map(|(tag_name, event_type, payload)| TrackTagNotification2D {
                track,
                tag_name,
                event_type,
                payload,
            })
            .collect()
    }
}
