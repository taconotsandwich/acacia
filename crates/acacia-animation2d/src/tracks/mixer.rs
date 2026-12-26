//! Multi-track 2D skeletal animation mixer (`TrackMixer2D`): crossfade chains,
//! `(from, to)` `AnimationFade` table, follow-on queue, `hold_previous`,
//! `BoneMask` partial-body layering, `ActiveTagTracker` events, and world-pose
//! constraint evaluation with live `DeformState2D` FFD lookup.

use std::collections::{BTreeMap, HashSet, VecDeque};

use acacia_animation_core::{ActiveTagTracker, AnimationFade, AnimationTagSample, TagEventType, TagPayload};
use acacia_core::AssetId;
use acacia_core::playback::PlaybackOwner;

use crate::skeleton::{
    CustomSkinData2D, Skeleton2D, SkeletonConstraintContext2D, SkeletonConstraintState2D, SkeletonPose2D, Skin2D,
    evaluate_pose_with_constraints,
};

use super::blend::{TimelineApplyParams, apply_clip_timelines};
use super::clip::{AnimationClip2D, PropertyId2D};
use super::deform::DeformState2D;
use super::entry::{
    MAX_MIX_TABLE_ENTRIES_2D, MAX_MIXING_FROM_PER_TRACK_2D, MAX_TRACK_QUEUE_2D, MAX_TRACKS_2D, QueuedTrackEntry2D,
    TrackEntry2D, TrackMixerError2D, TrackMixerSnapshot2D, TrackPlayOptions2D, TrackSlotSnapshot2D,
    validate_animation_fade,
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
    pub custom_skin: Option<&'a CustomSkinData2D>,
    /// Elapsed unscaled step seconds (`0.0` for static pose evaluation / scrubbing).
    pub delta_seconds: f32,
}

impl Default for TrackMixerApplyContext2D<'_> {
    fn default() -> Self {
        Self {
            skin: None,
            custom_skin: None,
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
            touched_scratch: HashSet::new(),
            incoming_props_scratch: HashSet::new(),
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
        self.tracks[track].queue.clear();
        Ok(self.install_entry_on_slot(track, Some(clip_id), options))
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
        self.tracks[track].queue.clear();
        let options = TrackPlayOptions2D::default().with_fade(fade);
        Ok(self.install_entry_on_slot(track, None, options))
    }

    /// Crossfades every currently occupied track to an `<empty>` animation over `fade`.
    pub fn set_empty_animations(&mut self, fade: AnimationFade) -> Result<(), TrackMixerError2D> {
        validate_animation_fade(fade)?;
        for track in 0..self.tracks.len() {
            if self.tracks[track].current.is_some() {
                self.tracks[track].queue.clear();
                let options = TrackPlayOptions2D::default().with_fade(fade);
                self.install_entry_on_slot(track, None, options);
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
            self.install_entry_on_slot(track, Some(clip_id), options);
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

    /// Appends an `<empty>` fade-out entry to `track`'s follow-on queue.
    pub fn queue_empty_animation(
        &mut self,
        track: usize,
        fade: AnimationFade,
        delay: Option<f32>,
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
        let options = TrackPlayOptions2D::default().with_fade(fade);
        if self.tracks[track].current.is_none() {
            self.install_entry_on_slot(track, None, options);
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
        let mut out = Vec::new();
        let Some(slot) = self.tracks.get_mut(track) else {
            return out;
        };
        slot.current = None;
        slot.queue.clear();
        for (tag_name, payload) in slot.tag_tracker.force_exit_all() {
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

    /// Clears active or queued entries owned by `owner`, fading active entries out over
    /// `fade` when `fade.seconds > 0.0` or hard-clearing them when `fade.seconds <= 0.0`.
    pub fn clear_owned(&mut self, owner: PlaybackOwner, fade: AnimationFade) -> Vec<TrackTagNotification2D> {
        if owner == PlaybackOwner::default() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for track in 0..self.tracks.len() {
            self.tracks[track].queue.retain(|q| q.owner != owner);
            let matches_current = self.tracks[track].current.as_ref().is_some_and(|e| e.owner == owner);
            if matches_current {
                if fade.seconds > 0.0 && fade.seconds.is_finite() {
                    let options = TrackPlayOptions2D::default().with_fade(fade);
                    self.install_entry_on_slot(track, None, options);
                } else {
                    out.extend(self.clear_track(track));
                }
            }
        }
        out
    }

    /// Captures a deterministic snapshot of all track cursors, crossfade chains,
    /// follow-on queues, and active tag trackers.
    pub fn capture_snapshot(&self) -> TrackMixerSnapshot2D {
        TrackMixerSnapshot2D {
            speed: self.speed,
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
        if snapshot.tracks.len() > MAX_TRACKS_2D {
            return Err(TrackMixerError2D::TrackOutOfBounds {
                track: snapshot.tracks.len(),
                max: MAX_TRACKS_2D,
            });
        }
        self.speed = snapshot.speed;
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
        pose.refresh_skin_activity(skeleton, ctx.skin, ctx.custom_skin);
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
        let dt = if ctx.delta_seconds.is_finite() && ctx.delta_seconds > 0.0 {
            ctx.delta_seconds * self.speed
        } else {
            0.0
        };

        deform_state.reset();
        constraint_state.reset_overrides();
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

            // Prune completed `<empty>` entry once its crossfade has finished.
            let prune_empty =
                current.is_empty_animation() && current.is_complete(0.0) && self.tracks[track_idx].queue.is_empty();
            if !prune_empty {
                self.tracks[track_idx].current = Some(current);
            }
        }

        let ffd_lookup = |slot: u16, attachment: &str| deform_state.offsets(slot, attachment);
        let constraint_ctx = SkeletonConstraintContext2D {
            skin: ctx.skin,
            custom_skin: ctx.custom_skin,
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
    ) -> &mut TrackEntry2D {
        let prev_clip = self.tracks[track].current.as_ref().and_then(TrackEntry2D::clip_id);
        let resolved_fade = options.fade.unwrap_or_else(|| self.mix_for(prev_clip, clip_id));

        let mut next = TrackEntry2D::new(clip_id, options, resolved_fade);
        if resolved_fade.seconds > 0.0
            && let Some(mut outgoing) = self.tracks[track].current.take()
        {
            // Flatten outgoing chain into bounded `next.mixing_from` in oldest-to-newest order.
            let mut chain = std::mem::take(&mut outgoing.mixing_from);
            chain.push(outgoing);
            if chain.len() > MAX_MIXING_FROM_PER_TRACK_2D {
                let drop_count = chain.len() - MAX_MIXING_FROM_PER_TRACK_2D;
                chain.drain(0..drop_count);
            }
            next.mixing_from = chain;
        } else {
            self.tracks[track].current = None;
        }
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
                        advance_entry_tree(active, real_before_switch, resolve_clip);
                    }
                    remaining_dt = (remaining_dt - real_before_switch).max(0.0);
                    let queued = self.tracks[track].queue.pop_front().expect("checked front");
                    let next_clip = queued.clip_id;
                    let next_opts = queued.into_options().with_fade(fade);
                    let installed = self.install_entry_on_slot(track, next_clip, next_opts);
                    if let Some(id) = installed.clip_id
                        && let Some(clip) = resolve_clip(id)
                    {
                        installed.ensure_cursor_initialized(clip.duration());
                    }
                    continue;
                }
            }

            if let Some(active) = self.tracks[track].current.as_mut() {
                advance_entry_tree(active, remaining_dt, resolve_clip);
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

fn reset_entry_step_markers<'a>(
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

fn advance_entry_tree<'a>(
    entry: &mut TrackEntry2D,
    dt: f32,
    resolve_clip: &impl Fn(AssetId) -> Option<&'a AnimationClip2D>,
) {
    if dt <= 0.0 {
        return;
    }

    for prev in &mut entry.mixing_from {
        advance_entry_tree(prev, dt, resolve_clip);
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
            entry.mixing_from.clear();
        }
    }

    if let Some(id) = entry.clip_id
        && let Some(clip) = resolve_clip(id)
        && entry.loop_mode == acacia_animation_core::LoopMode::Once
    {
        let dur = clip.duration().max(0.0);
        if prev_elapsed < dur && entry.track_elapsed >= dur {
            entry.just_completed = true;
        }
    }
}

fn collect_tag_samples_recursive<'a>(
    entry: &TrackEntry2D,
    weight_above: f32,
    resolve_clip: &impl Fn(AssetId) -> Option<&'a AnimationClip2D>,
    out: &mut Vec<AnimationTagSample<'a>>,
) {
    let mix = entry.mix_factor();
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
fn apply_entry_tree<'a>(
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
    let mix = entry.mix_factor();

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
                custom_skin: ctx.custom_skin,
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
                custom_skin: ctx.custom_skin,
            };
            apply_clip_timelines(skeleton, clip, pose, deform_state, constraint_state, touched, &params);
        }
    }
}
