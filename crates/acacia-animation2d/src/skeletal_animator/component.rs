//! [`Animator2D`] ECS component, `.node` descriptor field group, and multi-track
//! playback API backed by [`TrackMixer2D`] and [`PlaybackTable`].

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use acacia_animation_core::{
    ActiveTagTracker, AnimationFade, AnimationParameters, AnimationTag, AnimationUpdateMode, AnimatorParameterLayout,
    LoopMode, OverriddenParameter, ParameterLayout,
};
use acacia_core::playback::{
    PlaybackHandle, PlaybackOwner, PlaybackResult, PlaybackStatus, PlaybackStop, PlaybackTable,
};
use acacia_core::{AssetId, ClockId};
use acacia_ecs::Component;
use acacia_loader::Handle;
use glam::Vec2;

use crate::graph::AnimationGraph2D;
use crate::graph::eval::GraphInstance2D;
use crate::montage::{MontageInstance2D, OutgoingMontage2D};
use crate::skeleton::{
    BonePose2D, RuntimeSkinHandle2D, RuntimeSkinPin2D, Skeleton2D, SkeletonConstraintState2D, SkeletonPose2D, Skin2D,
};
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
    #[node_component(rename = "Graph", group = crate::node_descriptors::Animator2DGraphKey)]
    pub(crate) graph_instance: GraphInstance2D,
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
    #[node_component(skip, default = RuntimeSkinHandle2D::default())]
    pub(crate) runtime_skin: RuntimeSkinHandle2D,
    #[node_component(skip, default = None)]
    pub(crate) runtime_skin_binding: Option<Arc<RuntimeSkinPin2D>>,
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
    #[node_component(skip, default = RuntimeSkinHandle2D::INVALID)]
    pub(crate) bound_runtime_skin: RuntimeSkinHandle2D,
    #[node_component(skip, default = 0)]
    pub(crate) bound_runtime_skin_rev: u64,
    #[node_component(skip, default = 0)]
    pub(crate) restore_revision: u64,
    #[node_component(skip, default = BTreeMap::new())]
    pub(crate) slot_attachment_overrides: BTreeMap<u16, Option<String>>,
    #[node_component(skip, default = BTreeMap::new())]
    pub(crate) bone_local_overrides: BTreeMap<u16, (BonePose2D, f32)>,
    #[node_component(skip, default = BTreeMap::new())]
    pub(crate) ik_overrides_persistent: BTreeMap<u16, (f32, f32, i8)>,
    #[node_component(skip, default = BTreeMap::new())]
    pub(crate) transform_overrides_persistent: BTreeMap<u16, (f32, Vec2, Vec2, f32)>,
    #[node_component(skip, default = BTreeMap::new())]
    pub(crate) path_position_overrides_persistent: BTreeMap<u16, (f32, f32)>,
    #[node_component(skip, default = BTreeMap::new())]
    pub(crate) path_mix_overrides_persistent: BTreeMap<u16, (f32, Vec2)>,
    #[node_component(skip, default = BTreeMap::new())]
    pub(crate) physics_overrides_persistent: BTreeMap<u16, f32>,
    #[node_component(skip, default = AnimationParameters::new(&ParameterLayout::default()))]
    pub(crate) parameters: AnimationParameters,
    #[node_component(skip, default = AnimatorParameterLayout::default())]
    pub(crate) parameter_layout: AnimatorParameterLayout,
    #[node_component(skip, default = Vec::new())]
    pub(crate) parameter_overrides: Vec<OverriddenParameter>,
    #[node_component(skip, default = HashMap::new())]
    pub(crate) montage_instances: HashMap<String, MontageInstance2D>,
    #[node_component(skip, default = Vec::new())]
    pub(crate) outgoing_montages: Vec<OutgoingMontage2D>,
    #[node_component(skip, default = ActiveTagTracker::new())]
    pub(crate) graph_tag_tracker: ActiveTagTracker,
    #[node_component(skip, default = None)]
    pub(crate) last_synced_graph: Option<Arc<AnimationGraph2D>>,
    #[node_component(skip, default = 0)]
    pub(crate) playback_revision: u64,
}

/// Error returned when a script call on [`Animator2D`] cannot be performed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Animator2DError {
    /// The node is dead or carries no [`Animator2D`].
    MissingAnimator,
    /// The asset reference is empty.
    EmptyAsset,
    /// The asset table could not resolve the asset id under the expected type.
    UnresolvedAsset,
    /// Track index exceeds [`crate::tracks::MAX_TRACKS_2D`].
    TrackOutOfBounds,
    /// The requested track has no active entry.
    TrackNotActive,
    /// The predecessor playback handle is not active or queued on any track.
    PredecessorNotFound,
    /// The track follow-on queue is at capacity.
    QueueFull,
    /// The directed mix transition table is at capacity.
    MixTableFull,
    /// A bone, slot, or constraint index is out of valid bounds.
    IndexOutOfRange,
    /// Fade duration or curve parameters are invalid.
    InvalidFade,
    /// Playback speed is not finite or is negative.
    InvalidSpeed,
    /// Blend alpha or mix weight is outside `0.0..=1.0` or not finite.
    InvalidAlpha,
    /// A numeric parameter (delay, seek time, vector, softness, or bend) is invalid.
    InvalidParameter,
    /// The runtime skin was made in another world, or its world is gone.
    InvalidRuntimeSkin,
}

impl core::fmt::Display for Animator2DError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str(match self {
            Self::MissingAnimator => "the node has no Animator2D",
            Self::EmptyAsset => "the animation asset reference is empty",
            Self::UnresolvedAsset => "the animation asset could not be resolved",
            Self::TrackOutOfBounds => "track index exceeds maximum track count",
            Self::TrackNotActive => "track has no active entry",
            Self::PredecessorNotFound => "predecessor playback handle is not active or queued",
            Self::QueueFull => "track follow-on queue is full",
            Self::MixTableFull => "mix transition table is full",
            Self::IndexOutOfRange => "bone, slot, or constraint index is out of bounds",
            Self::InvalidFade => "animation fade duration or curve is invalid",
            Self::InvalidSpeed => "animation speed must be finite and not negative",
            Self::InvalidAlpha => "blend weight must be finite in 0.0..=1.0",
            Self::InvalidParameter => "invalid animation parameter",
            Self::InvalidRuntimeSkin => "the runtime skin does not belong to this world",
        })
    }
}

impl core::error::Error for Animator2DError {}

impl Default for Animator2D {
    fn default() -> Self {
        Self::new(Handle::new(AssetId::NIL))
    }
}

impl Animator2D {
    /// Creates an [`Animator2D`] bound to `skeleton` with `LoopMode::Loop`,
    /// `auto_play = true`, `speed = 1.0`, `AnimationUpdateMode::Frame`, and
    /// `ClockId::GAME`.
    pub(crate) fn new(skeleton: Handle<Skeleton2D>) -> Self {
        Self {
            skeleton,
            skin: Handle::new(AssetId::NIL),
            clip: Handle::new(AssetId::NIL),
            graph_instance: GraphInstance2D::new(AssetId::NIL, 0),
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
            runtime_skin: RuntimeSkinHandle2D::INVALID,
            runtime_skin_binding: None,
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
            bound_runtime_skin: RuntimeSkinHandle2D::INVALID,
            bound_runtime_skin_rev: 0,
            restore_revision: 0,
            slot_attachment_overrides: BTreeMap::new(),
            bone_local_overrides: BTreeMap::new(),
            ik_overrides_persistent: BTreeMap::new(),
            transform_overrides_persistent: BTreeMap::new(),
            path_position_overrides_persistent: BTreeMap::new(),
            path_mix_overrides_persistent: BTreeMap::new(),
            physics_overrides_persistent: BTreeMap::new(),
            parameters: AnimationParameters::new(&ParameterLayout::default()),
            parameter_layout: AnimatorParameterLayout::default(),
            parameter_overrides: Vec::new(),
            montage_instances: HashMap::new(),
            outgoing_montages: Vec::new(),
            graph_tag_tracker: ActiveTagTracker::new(),
            last_synced_graph: None,
            playback_revision: 0,
        }
    }

    pub(crate) fn skeleton(&self) -> &Handle<Skeleton2D> {
        &self.skeleton
    }

    /// Binds a different [`Skeleton2D`] handle, terminating any running owned
    /// playbacks on the old skeleton as [`PlaybackResult::TargetLost`] and
    /// resetting runtime pose/constraint buffers.
    pub(crate) fn set_skeleton_handle(&mut self, skeleton: Handle<Skeleton2D>) {
        if self.skeleton.id() != skeleton.id() {
            self.reset_for_skeleton_change();
        }
        self.skeleton = skeleton;
    }

    pub(crate) fn reset_for_skeleton_change(&mut self) {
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
        self.bound_runtime_skin_rev = 0;
        self.resolved_clip_refs = 0;
        self.initial_clip_started = false;
        self.pose_dirty = true;
    }

    pub(crate) fn skin(&self) -> &Handle<Skin2D> {
        &self.skin
    }

    pub(crate) fn set_skin_handle(&mut self, skin: Handle<Skin2D>) {
        if self.skin.id() != skin.id() {
            self.bound_skin_ptr = 0;
            self.pose_dirty = true;
        }
        self.skin = skin;
    }

    pub(crate) fn runtime_skin(&self) -> RuntimeSkinHandle2D {
        self.runtime_skin
    }

    pub(crate) fn set_runtime_skin_handle(&mut self, runtime_skin: RuntimeSkinHandle2D) {
        self.set_runtime_skin_binding(runtime_skin, None);
    }

    pub(crate) fn set_runtime_skin_binding(
        &mut self,
        runtime_skin: RuntimeSkinHandle2D,
        binding: Option<Arc<RuntimeSkinPin2D>>,
    ) {
        if self.runtime_skin != runtime_skin {
            self.runtime_skin = runtime_skin;
            self.pose_dirty = true;
        }
        self.runtime_skin_binding = binding;
    }

    pub(crate) fn clip(&self) -> &Handle<AnimationClip2D> {
        &self.clip
    }

    pub(crate) fn set_clip_handle(&mut self, clip: Handle<AnimationClip2D>) {
        if self.clip.id() != clip.id() {
            self.initial_clip_started = false;
            self.pose_dirty = true;
        }
        self.clip = clip;
    }

    pub(crate) fn loop_mode(&self) -> LoopMode {
        self.loop_mode
    }

    pub(crate) fn set_loop_mode(&mut self, loop_mode: LoopMode) {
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

    #[must_use]
    pub fn with_auto_play(mut self, auto_play: bool) -> Self {
        self.set_auto_play(auto_play);
        self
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

    #[must_use]
    pub fn with_speed(mut self, speed: f32) -> Self {
        self.set_speed(speed);
        self
    }

    pub fn update_mode(&self) -> AnimationUpdateMode {
        self.update_mode
    }

    pub fn set_update_mode(&mut self, mode: AnimationUpdateMode) {
        self.update_mode = mode;
    }

    #[must_use]
    pub fn with_update_mode(mut self, mode: AnimationUpdateMode) -> Self {
        self.set_update_mode(mode);
        self
    }

    pub fn clock(&self) -> &str {
        self.clock.as_str()
    }

    pub fn set_clock(&mut self, clock: &str) {
        if let Ok(clock_id) = ClockId::new(clock) {
            self.clock = clock_id;
        }
    }

    #[must_use]
    pub fn with_clock(mut self, clock: &str) -> Self {
        self.set_clock(clock);
        self
    }

    pub(crate) fn clock_id(&self) -> ClockId {
        self.clock
    }

    pub(crate) fn set_clock_id(&mut self, clock: ClockId) {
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

    #[must_use]
    pub fn with_flip_x(mut self, flip_x: bool) -> Self {
        self.set_flip_x(flip_x);
        self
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

    #[must_use]
    pub fn with_flip_y(mut self, flip_y: bool) -> Self {
        self.set_flip_y(flip_y);
        self
    }

    pub(crate) fn pose(&self) -> &SkeletonPose2D {
        &self.pose
    }

    pub(crate) fn pose_mut(&mut self) -> &mut SkeletonPose2D {
        self.pose_dirty = true;
        &mut self.pose
    }

    pub(crate) fn deform_state(&self) -> &DeformState2D {
        &self.deform_state
    }

    #[cfg(test)]
    pub(crate) fn constraint_state(&self) -> &SkeletonConstraintState2D {
        &self.constraint_state
    }

    #[cfg(test)]
    pub(crate) fn mixer(&self) -> &TrackMixer2D {
        &self.mixer
    }

    #[cfg(test)]
    pub(crate) fn track(&self, track: usize) -> Option<&TrackEntry2D> {
        self.mixer.track(track)
    }

    /// Returns `true` if `tag` is active on any track or graph clip of this animator.
    pub fn is_tag_active(&self, tag: &AnimationTag) -> bool {
        self.is_tag_active_named(&tag.name)
    }

    pub(crate) fn is_tag_active_named(&self, tag_name: &str) -> bool {
        self.mixer.is_tag_active(tag_name) || self.graph_tag_tracker.is_active(tag_name)
    }

    #[cfg(test)]
    pub(crate) fn restore_revision(&self) -> u64 {
        self.restore_revision
    }

    // --- Direct multi-track playback ----------------------------------------

    #[cfg(test)]
    pub(crate) fn play_track_handle(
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

    pub(crate) fn set_empty_track_inner(
        &mut self,
        track: usize,
        fade: AnimationFade,
    ) -> Result<&mut TrackEntry2D, TrackMixerError2D> {
        self.mixer.set_empty_animation(track, fade)?;
        self.mixer.drain_playback_outcomes(&mut self.playbacks);
        self.pose_dirty = true;
        Ok(self.mixer.track_mut(track).expect("installed empty track entry"))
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
    pub(crate) fn issue_playback(&self) -> PlaybackHandle {
        self.playbacks.issue()
    }

    #[cfg(any(test, feature = "native-scripts"))]
    pub(crate) fn play_track_owned(
        &mut self,
        track: usize,
        clip: Handle<AnimationClip2D>,
        options: TrackPlayOptions2D,
    ) -> PlaybackHandle {
        let handle = self.issue_playback();
        self.play_track_owned_as(handle, track, clip, options);
        handle
    }

    pub(crate) fn play_track_owned_as(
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

    #[cfg(test)]
    pub(crate) fn queue_track_owned(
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

    pub(crate) fn queue_track_owned_as(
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
        if self.stop_montage_playback(handle, stop) {
            return;
        }
        if self.stop_channel_playback(handle) {
            return;
        }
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
        let owned: Vec<PlaybackHandle> = self.playbacks.active_owned_by(owner).collect();
        for handle in owned {
            let montage_stop = self
                .montage_instances
                .values()
                .find(|inst| inst.handle == handle)
                .map(|inst| inst.on_owner_exit);
            if let Some(m_stop) = montage_stop {
                self.stop_montage_playback(handle, m_stop);
            } else {
                self.stop_channel_playback(handle);
            }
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
        self.release_owned_parameters(owner);
        self.playbacks.release_owner(owner);
        self.prune_unused_clip_handles();
        self.pose_dirty = true;
    }

    pub fn query_playback(&self, handle: PlaybackHandle) -> PlaybackStatus {
        self.playbacks.state(handle)
    }

    pub(crate) fn playbacks(&self) -> &PlaybackTable {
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
