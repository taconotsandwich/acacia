//! [`Animator2D`] ECS component, `.node` descriptor field group, and multi-track
//! playback API backed by [`TrackMixer2D`] and [`PlaybackTable`].

use std::collections::BTreeMap;
use std::sync::Arc;

use acacia_animation_core::{AnimationFade, AnimationUpdateMode, LoopMode};
use acacia_core::playback::{
    PlaybackHandle, PlaybackOwner, PlaybackResult, PlaybackStatus, PlaybackStop, PlaybackTable,
};
use acacia_core::{AssetId, ClockId};
use acacia_ecs::Component;
use acacia_loader::Handle;

use crate::skeleton::{CustomSkinHandle2D, Skeleton2D, SkeletonConstraintState2D, SkeletonPose2D, Skin2D};
use crate::tracks::{
    AnimationClip2D, DeformState2D, TrackEntry2D, TrackMixer2D, TrackMixerError2D, TrackPlayOptions2D,
    TrackTagNotification2D,
};

/// Single-key `.node` field group for [`Animator2D::speed`]: a non-negative
/// finite `f32` defaulting to `1.0` when omitted.
pub(crate) struct NonNegativeFiniteF32Key;

impl acacia_node::DescriptorFieldGroup for NonNegativeFiniteF32Key {
    type Value = f32;

    #[cfg(feature = "authoring")]
    fn group_fields(field: &str, display: &str) -> Vec<acacia_api_desc::FieldDescriptor> {
        vec![acacia_api_desc::FieldDescriptor::new(field, acacia_api_desc::FieldType::F32).with_display_name(display)]
    }

    #[cfg(not(feature = "authoring"))]
    fn group_fields(field: &str, _: &str) -> Vec<acacia_api_desc::FieldDescriptor> {
        vec![acacia_api_desc::FieldDescriptor::new(
            field,
            acacia_api_desc::FieldType::F32,
        )]
    }

    fn encode_group(value: &Self::Value, field: &str, table: &mut acacia_binary::Table) {
        use acacia_node::DescriptorField;
        table.insert(field.to_string(), value.encode_field());
    }

    fn decode_group(
        component: &str,
        field: &str,
        table: &acacia_binary::Table,
    ) -> Result<Self::Value, acacia_node::NodeError> {
        let Some(value) = table.get(field) else {
            return Ok(1.0);
        };
        let Some(number) = value.as_float().or_else(|| value.as_integer().map(|v| v as f64)) else {
            return Err(acacia_node::node_component::field_error(
                component,
                field,
                "must be a number",
            ));
        };
        let speed = number as f32;
        if !speed.is_finite() || speed < 0.0 {
            return Err(acacia_node::node_component::field_error(
                component,
                field,
                "must be finite and not negative",
            ));
        }
        Ok(if speed == 0.0 { 0.0 } else { speed })
    }
}

/// 2D skeletal animation controller driving multi-track [`AnimationClip2D`]
/// blending, FFD mesh deformation, interleaved 2D constraints, owned
/// [`PlaybackTable`] outcomes, [`acacia_animation_core::AnimationTagEvent`]s,
/// and [`super::CHECKPOINT_DOMAIN_2D`] rollback snapshots.
#[derive(Debug, Clone, Component, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.animation.Animator2D",
    icon = acacia_node::EditorIcons::FILM,
    category = Animation,
    dimension = Requires2D
)]
#[component(enableable)]
pub struct Animator2D {
    #[node_component(rename = "Skeleton")]
    pub(crate) skeleton: Handle<Skeleton2D>,
    #[node_component(rename = "Skin")]
    pub(crate) skin: Handle<Skin2D>,
    #[node_component(rename = "Clip")]
    pub(crate) clip: Handle<AnimationClip2D>,
    #[node_component(rename = "LoopMode", display = "Loop Mode", default = LoopMode::Loop)]
    pub(crate) loop_mode: LoopMode,
    #[node_component(rename = "AutoPlay", display = "Auto Play", default = true)]
    pub(crate) auto_play: bool,
    #[node_component(rename = "Speed", group = NonNegativeFiniteF32Key)]
    pub(crate) speed: f32,
    #[node_component(rename = "UpdateMode", display = "Update Mode")]
    pub(crate) update_mode: AnimationUpdateMode,
    #[node_component(rename = "Clock", default = ClockId::GAME)]
    pub(crate) clock: ClockId,
    #[node_component(rename = "FlipX", display = "Flip X")]
    pub(crate) flip_x: bool,
    #[node_component(rename = "FlipY", display = "Flip Y")]
    pub(crate) flip_y: bool,
    #[node_component(skip, default = TrackMixer2D::new())]
    pub(crate) mixer: TrackMixer2D,
    #[node_component(skip, default = SkeletonPose2D::empty())]
    pub(crate) pose: SkeletonPose2D,
    #[node_component(skip, default = DeformState2D::new())]
    pub(crate) deform_state: DeformState2D,
    #[node_component(skip, default = SkeletonConstraintState2D::empty())]
    pub(crate) constraint_state: SkeletonConstraintState2D,
    #[node_component(skip, default = CustomSkinHandle2D::default())]
    pub(crate) custom_skin: CustomSkinHandle2D,
    #[node_component(skip, default = PlaybackTable::new())]
    pub(crate) playbacks: PlaybackTable,
    #[node_component(skip, default = Vec::new())]
    pub(crate) pending_tags: Vec<TrackTagNotification2D>,
    #[node_component(skip, default = BTreeMap::new())]
    pub(crate) clip_handles: BTreeMap<uuid::Uuid, Handle<AnimationClip2D>>,
    #[node_component(skip, default = Vec::new())]
    pub(crate) referenced_clips_scratch: Vec<AssetId>,
    #[node_component(skip, default = Vec::new())]
    pub(crate) loaded_clips_scratch: Vec<(AssetId, Arc<AnimationClip2D>)>,
    #[node_component(skip, default = Vec::new())]
    pub(crate) failed_clips_scratch: Vec<AssetId>,
    #[node_component(skip, default = false)]
    pub(crate) initial_clip_started: bool,
    #[node_component(skip, default = true)]
    pub(crate) pose_dirty: bool,
    #[node_component(skip, default = 0)]
    pub(crate) resolved_clip_refs: usize,
    #[node_component(skip, default = 0)]
    pub(crate) bound_skeleton_ptr: usize,
    #[node_component(skip, default = 0)]
    pub(crate) bound_skin_ptr: usize,
    #[node_component(skip, default = CustomSkinHandle2D::INVALID)]
    pub(crate) bound_custom_skin: CustomSkinHandle2D,
    #[node_component(skip, default = 0)]
    pub(crate) bound_custom_skin_rev: u64,
    #[node_component(skip, default = 0)]
    pub(crate) restore_revision: u64,
}

impl Default for Animator2D {
    fn default() -> Self {
        Self::new(Handle::new(AssetId::NIL))
    }
}

impl Animator2D {
    /// Creates an [`Animator2D`] bound to `skeleton` with `LoopMode::Loop`,
    /// `auto_play = true`, `speed = 1.0`, `AnimationUpdateMode::Frame`, and
    /// `ClockId::GAME`.
    pub fn new(skeleton: Handle<Skeleton2D>) -> Self {
        Self {
            skeleton,
            skin: Handle::new(AssetId::NIL),
            clip: Handle::new(AssetId::NIL),
            loop_mode: LoopMode::Loop,
            auto_play: true,
            speed: 1.0,
            update_mode: AnimationUpdateMode::Frame,
            clock: ClockId::GAME,
            flip_x: false,
            flip_y: false,
            mixer: TrackMixer2D::new(),
            pose: SkeletonPose2D::empty(),
            deform_state: DeformState2D::new(),
            constraint_state: SkeletonConstraintState2D::empty(),
            custom_skin: CustomSkinHandle2D::INVALID,
            playbacks: PlaybackTable::new(),
            pending_tags: Vec::new(),
            clip_handles: BTreeMap::new(),
            referenced_clips_scratch: Vec::new(),
            loaded_clips_scratch: Vec::new(),
            failed_clips_scratch: Vec::new(),
            initial_clip_started: false,
            pose_dirty: true,
            resolved_clip_refs: 0,
            bound_skeleton_ptr: 0,
            bound_skin_ptr: 0,
            bound_custom_skin: CustomSkinHandle2D::INVALID,
            bound_custom_skin_rev: 0,
            restore_revision: 0,
        }
    }

    pub fn skeleton(&self) -> &Handle<Skeleton2D> {
        &self.skeleton
    }

    /// Binds a different [`Skeleton2D`] handle, terminating any running owned
    /// playbacks on the old skeleton as [`PlaybackResult::TargetLost`] and
    /// resetting runtime pose/constraint buffers.
    pub fn set_skeleton(&mut self, skeleton: Handle<Skeleton2D>) {
        if self.skeleton.id() != skeleton.id() {
            for track in 0..self.mixer.track_count() {
                let exited = self.mixer.clear_track_with_result(track, PlaybackResult::TargetLost);
                self.pending_tags.extend(exited);
            }
            self.mixer.drain_playback_outcomes(&mut self.playbacks);
            self.clip_handles.clear();
            self.referenced_clips_scratch.clear();
            self.loaded_clips_scratch.clear();
            self.failed_clips_scratch.clear();
            self.pose = SkeletonPose2D::empty();
            self.deform_state.reset();
            self.constraint_state = SkeletonConstraintState2D::empty();
            self.bound_skeleton_ptr = 0;
            self.bound_skin_ptr = 0;
            self.bound_custom_skin_rev = 0;
            self.resolved_clip_refs = 0;
            self.initial_clip_started = false;
            self.pose_dirty = true;
        }
        self.skeleton = skeleton;
    }

    pub fn skin(&self) -> &Handle<Skin2D> {
        &self.skin
    }

    pub fn set_skin(&mut self, skin: Handle<Skin2D>) {
        if self.skin.id() != skin.id() {
            self.bound_skin_ptr = 0;
            self.pose_dirty = true;
        }
        self.skin = skin;
    }

    pub fn custom_skin(&self) -> CustomSkinHandle2D {
        self.custom_skin
    }

    pub fn set_custom_skin(&mut self, custom_skin: CustomSkinHandle2D) {
        if self.custom_skin != custom_skin {
            self.custom_skin = custom_skin;
            self.pose_dirty = true;
        }
    }

    pub fn clip(&self) -> &Handle<AnimationClip2D> {
        &self.clip
    }

    pub fn set_clip(&mut self, clip: Handle<AnimationClip2D>) {
        if self.clip.id() != clip.id() {
            self.initial_clip_started = false;
            self.pose_dirty = true;
        }
        self.clip = clip;
    }

    pub fn loop_mode(&self) -> LoopMode {
        self.loop_mode
    }

    pub fn set_loop_mode(&mut self, loop_mode: LoopMode) {
        self.loop_mode = loop_mode;
    }

    pub fn auto_play(&self) -> bool {
        self.auto_play
    }

    pub fn set_auto_play(&mut self, auto_play: bool) {
        if self.auto_play != auto_play {
            self.auto_play = auto_play;
            if auto_play && !self.initial_clip_started {
                self.pose_dirty = true;
            }
        }
    }

    pub fn speed(&self) -> f32 {
        self.speed
    }

    /// Sets the playback speed multiplier (`>= 0.0`, finite). Out-of-range
    /// values are ignored.
    pub fn set_speed(&mut self, speed: f32) {
        if speed.is_finite() && speed >= 0.0 {
            self.speed = speed;
            let _ = self.mixer.set_speed(speed);
        }
    }

    pub fn update_mode(&self) -> AnimationUpdateMode {
        self.update_mode
    }

    pub fn set_update_mode(&mut self, mode: AnimationUpdateMode) {
        self.update_mode = mode;
    }

    pub fn clock(&self) -> &str {
        self.clock.as_str()
    }

    pub fn set_clock(&mut self, clock: &str) {
        if let Ok(clock_id) = ClockId::new(clock) {
            self.clock = clock_id;
        }
    }

    pub fn clock_id(&self) -> ClockId {
        self.clock
    }

    pub fn set_clock_id(&mut self, clock: ClockId) {
        self.clock = clock;
    }

    pub fn flip_x(&self) -> bool {
        self.flip_x
    }

    pub fn set_flip_x(&mut self, flip_x: bool) {
        if self.flip_x != flip_x {
            self.flip_x = flip_x;
            self.pose_dirty = true;
        }
    }

    pub fn flip_y(&self) -> bool {
        self.flip_y
    }

    pub fn set_flip_y(&mut self, flip_y: bool) {
        if self.flip_y != flip_y {
            self.flip_y = flip_y;
            self.pose_dirty = true;
        }
    }

    pub fn pose(&self) -> &SkeletonPose2D {
        &self.pose
    }

    pub fn pose_mut(&mut self) -> &mut SkeletonPose2D {
        self.pose_dirty = true;
        &mut self.pose
    }

    pub fn deform_state(&self) -> &DeformState2D {
        &self.deform_state
    }

    pub fn constraint_state(&self) -> &SkeletonConstraintState2D {
        &self.constraint_state
    }

    pub fn mixer(&self) -> &TrackMixer2D {
        &self.mixer
    }

    pub fn default_fade(&self) -> AnimationFade {
        self.mixer.default_fade()
    }

    pub fn set_default_fade(&mut self, fade: AnimationFade) -> Result<(), TrackMixerError2D> {
        self.mixer.set_default_fade(fade)
    }

    pub fn set_mix(&mut self, from: AssetId, to: AssetId, fade: AnimationFade) -> Result<(), TrackMixerError2D> {
        self.mixer.set_mix(from, to, fade)
    }

    pub fn mix_for(&self, from: Option<AssetId>, to: Option<AssetId>) -> AnimationFade {
        self.mixer.mix_for(from, to)
    }

    pub fn track(&self, track: usize) -> Option<&TrackEntry2D> {
        self.mixer.track(track)
    }

    /// Returns `true` if `tag_name` is active on any track of this animator.
    pub fn is_tag_active(&self, tag_name: &str) -> bool {
        self.mixer.is_tag_active(tag_name)
    }

    pub fn restore_revision(&self) -> u64 {
        self.restore_revision
    }

    // --- Direct multi-track playback ----------------------------------------

    pub fn play_track(
        &mut self,
        track: usize,
        clip: Handle<AnimationClip2D>,
        options: TrackPlayOptions2D,
    ) -> Result<&mut TrackEntry2D, TrackMixerError2D> {
        let clip_id = clip.id();
        if clip_id != AssetId::NIL {
            self.clip_handles.insert(clip_id.value(), clip);
        }
        if track == 0 {
            self.initial_clip_started = true;
        }
        self.pose_dirty = true;
        let opts = options.with_playback(PlaybackHandle::INVALID);
        let err = self.mixer.set_animation(track, clip_id, opts).err();
        self.mixer.drain_playback_outcomes(&mut self.playbacks);
        if let Some(err) = err {
            self.prune_unused_clip_handles();
            return Err(err);
        }
        Ok(self.mixer.track_mut(track).expect("installed track entry"))
    }

    pub fn queue_track(
        &mut self,
        track: usize,
        clip: Handle<AnimationClip2D>,
        delay: Option<f32>,
        options: TrackPlayOptions2D,
    ) -> Result<(), TrackMixerError2D> {
        let clip_id = clip.id();
        let opts = options.with_playback(PlaybackHandle::INVALID);
        self.mixer.queue_animation(track, clip_id, delay, opts)?;
        self.clip_handles.insert(clip_id.value(), clip);
        if track == 0 {
            self.initial_clip_started = true;
        }
        self.pose_dirty = true;
        self.mixer.drain_playback_outcomes(&mut self.playbacks);
        Ok(())
    }

    pub fn set_empty_track(
        &mut self,
        track: usize,
        fade: AnimationFade,
    ) -> Result<&mut TrackEntry2D, TrackMixerError2D> {
        self.mixer.set_empty_animation(track, fade)?;
        self.mixer.drain_playback_outcomes(&mut self.playbacks);
        self.pose_dirty = true;
        Ok(self.mixer.track_mut(track).expect("installed empty track entry"))
    }

    pub fn set_empty_tracks(&mut self, fade: AnimationFade) -> Result<(), TrackMixerError2D> {
        self.mixer.set_empty_animations(fade)?;
        self.mixer.drain_playback_outcomes(&mut self.playbacks);
        self.pose_dirty = true;
        Ok(())
    }

    pub fn queue_empty_track(
        &mut self,
        track: usize,
        fade: AnimationFade,
        delay: Option<f32>,
    ) -> Result<(), TrackMixerError2D> {
        self.mixer.queue_empty_animation(track, fade, delay)?;
        self.mixer.drain_playback_outcomes(&mut self.playbacks);
        self.pose_dirty = true;
        Ok(())
    }

    pub fn clear_track(&mut self, track: usize) {
        let exited = self.mixer.clear_track(track);
        self.pending_tags.extend(exited);
        self.mixer.drain_playback_outcomes(&mut self.playbacks);
        self.prune_unused_clip_handles();
        self.pose_dirty = true;
    }

    pub fn clear_tracks(&mut self) {
        let exited = self.mixer.clear_tracks();
        self.pending_tags.extend(exited);
        self.mixer.drain_playback_outcomes(&mut self.playbacks);
        self.clip_handles.clear();
        self.referenced_clips_scratch.clear();
        self.pose_dirty = true;
    }

    // --- Owned playback (`PlaybackTable`) -----------------------------------

    /// Reserves a [`PlaybackHandle`] for a deferred playback command.
    pub fn issue_playback(&self) -> PlaybackHandle {
        self.playbacks.issue()
    }

    pub fn play_track_owned(
        &mut self,
        track: usize,
        clip: Handle<AnimationClip2D>,
        options: TrackPlayOptions2D,
    ) -> PlaybackHandle {
        let handle = self.issue_playback();
        self.play_track_owned_as(handle, track, clip, options);
        handle
    }

    pub fn play_track_owned_as(
        &mut self,
        handle: PlaybackHandle,
        track: usize,
        clip: Handle<AnimationClip2D>,
        options: TrackPlayOptions2D,
    ) {
        if !self.playbacks.begin(handle, options.owner) {
            return;
        }
        let clip_id = clip.id();
        let opts = options.with_playback(handle);
        if self.mixer.set_animation(track, clip_id, opts).is_err() {
            self.playbacks.finish(handle, PlaybackResult::Rejected);
            return;
        }
        self.clip_handles.insert(clip_id.value(), clip);
        if track == 0 {
            self.initial_clip_started = true;
        }
        self.pose_dirty = true;
        self.mixer.drain_playback_outcomes(&mut self.playbacks);
    }

    pub fn queue_track_owned(
        &mut self,
        track: usize,
        clip: Handle<AnimationClip2D>,
        delay: Option<f32>,
        options: TrackPlayOptions2D,
    ) -> PlaybackHandle {
        let handle = self.issue_playback();
        self.queue_track_owned_as(handle, track, clip, delay, options);
        handle
    }

    pub fn queue_track_owned_as(
        &mut self,
        handle: PlaybackHandle,
        track: usize,
        clip: Handle<AnimationClip2D>,
        delay: Option<f32>,
        options: TrackPlayOptions2D,
    ) {
        if !self.playbacks.begin(handle, options.owner) {
            return;
        }
        let clip_id = clip.id();
        let opts = options.with_playback(handle);
        if self.mixer.queue_animation(track, clip_id, delay, opts).is_err() {
            self.playbacks.finish(handle, PlaybackResult::Rejected);
            return;
        }
        self.clip_handles.insert(clip_id.value(), clip);
        if track == 0 {
            self.initial_clip_started = true;
        }
        self.pose_dirty = true;
        self.mixer.drain_playback_outcomes(&mut self.playbacks);
    }

    pub fn stop_playback(&mut self, handle: PlaybackHandle, stop: PlaybackStop) {
        let exited = self.mixer.stop_playback(handle, stop);
        self.pending_tags.extend(exited);
        self.mixer.drain_playback_outcomes(&mut self.playbacks);
        self.prune_unused_clip_handles();
        self.pose_dirty = true;
    }

    pub fn release_playback(&mut self, handle: PlaybackHandle) {
        self.playbacks.release(handle);
    }

    pub fn release_owner(&mut self, owner: PlaybackOwner, stop: PlaybackStop) {
        if owner == PlaybackOwner::NONE {
            return;
        }
        let fade = match stop {
            PlaybackStop::BlendOut => self.mixer.default_fade(),
            PlaybackStop::Immediate => AnimationFade {
                seconds: 0.0,
                ..self.mixer.default_fade()
            },
        };
        let exited = self.mixer.clear_owned(owner, fade);
        self.pending_tags.extend(exited);
        self.mixer.drain_playback_outcomes(&mut self.playbacks);
        let remaining: Vec<PlaybackHandle> = self.playbacks.active_owned_by(owner).collect();
        for handle in remaining {
            self.playbacks.finish(handle, PlaybackResult::Cancelled);
        }
        self.playbacks.release_owner(owner);
        self.prune_unused_clip_handles();
        self.pose_dirty = true;
    }

    pub fn query_playback(&self, handle: PlaybackHandle) -> PlaybackStatus {
        self.playbacks.state(handle)
    }

    pub fn playbacks(&self) -> &PlaybackTable {
        &self.playbacks
    }

    pub(crate) fn prune_unused_clip_handles(&mut self) {
        if self.clip_handles.is_empty() {
            return;
        }
        self.mixer
            .collect_referenced_clip_ids_into(&mut self.referenced_clips_scratch);
        self.prune_clip_handles_against_referenced();
    }

    pub(crate) fn prune_clip_handles_against_referenced(&mut self) {
        if self.clip_handles.len() > self.referenced_clips_scratch.len() {
            let refs = &self.referenced_clips_scratch;
            self.clip_handles
                .retain(|uuid, _| refs.iter().any(|id| id.value() == *uuid));
        }
    }
}
