//! Engine-internal API for `acacia-animation3d`.
//!
//! Hosts engine-only constructors, field accessors, method wrappers, and
//! `checked_write` validation/apply helpers used by FFI bindings, loaders,
//! editors, importers, and integration tests without exposing non-script types
//! or public fields on [`crate::script`].

pub mod checkpoints;
pub mod ragdoll;

use std::collections::HashMap;
use std::sync::Arc;

use acacia_core::playback::{PlaybackHandle, PlaybackOwner, PlaybackStop, PlaybackTable};
use acacia_core::{AssetId, ClockId, SkinInfluences};
use acacia_loader::{AssetServer, Handle};
use acacia_value::Value;
use glam::{Mat4, Vec3};

use crate::clip::{AdditiveMode, AnimationClip3D, ClipStreamError, ClipTrackStorage, LoopMode, RootMotionTrack};
use crate::clip_source::AnimationClipSource;
use crate::components::{AnimationStateError, Animator3D, AnimatorState, OutgoingMontage};
use crate::graph::descriptor::AnimationParameterKind;
use crate::graph::eval::{
    AnimationFade, AnimationRestart, AnimationSeekEvents, AnimationSync, FollowOnOptions, GraphInstance,
    PlayStateOptions, StateTarget,
};
use crate::graph::node::{AnimationGraph3D, GraphNode, StateDebugInfo};
use crate::graph::parameter::{AnimationParameters, ParameterLayout};
use crate::lod_mode::AnimationLodMode;
use crate::montage::{
    BlendParams, Montage3D, MontageInstance, MontageInterruption, MontagePlayOptions, MontageSection,
    MontageSectionError, SlotReplacement,
};
use crate::morph::{MorphTarget, MorphTargetData};
use crate::motion_matching::database::{MotionDatabase, TagMask};
use crate::motion_matching::features::MotionFeatureSchema;
use crate::pose::{BoneMask, PoseBuffer};
use crate::retarget::{RetargetBinding, RetargetBone, RetargetError, RetargetMap};
use crate::root_motion::{RootMotionDelta, RootMotionMode};
use crate::skeleton::{BoneLodLevel, BoneTransform, Skeleton3D, SkeletonError};
use crate::skinning::Skin3D;
use crate::sync::SyncMarker;
use crate::tags::{AnimationTag, AnimationTagEvent, TagPayload};
use crate::update_mode::AnimationUpdateMode;

// ---------------------------------------------------------------------------
// AnimationClip3D
// ---------------------------------------------------------------------------

pub fn clip_new(skeleton_id: AssetId, duration: f32, sample_rate: f32) -> AnimationClip3D {
    AnimationClip3D::new(skeleton_id, duration, sample_rate)
}

pub fn clip_skeleton_id(clip: &AnimationClip3D) -> AssetId {
    clip.skeleton_id
}

pub fn clip_skeleton_id_mut(clip: &mut AnimationClip3D) -> &mut AssetId {
    &mut clip.skeleton_id
}

pub fn clip_duration_mut(clip: &mut AnimationClip3D) -> &mut f32 {
    &mut clip.duration
}

pub fn clip_sample_rate_mut(clip: &mut AnimationClip3D) -> &mut f32 {
    &mut clip.sample_rate
}

pub fn clip_loop_mode(clip: &AnimationClip3D) -> LoopMode {
    clip.loop_mode
}

pub fn clip_loop_mode_mut(clip: &mut AnimationClip3D) -> &mut LoopMode {
    &mut clip.loop_mode
}

pub fn clip_tracks(clip: &AnimationClip3D) -> &ClipTrackStorage {
    &clip.tracks
}

pub fn clip_tracks_mut(clip: &mut AnimationClip3D) -> &mut ClipTrackStorage {
    &mut clip.tracks
}

pub fn clip_tags(clip: &AnimationClip3D) -> &[AnimationTag] {
    &clip.tags
}

pub fn clip_tags_mut(clip: &mut AnimationClip3D) -> &mut Vec<AnimationTag> {
    &mut clip.tags
}

pub fn clip_sync_markers(clip: &AnimationClip3D) -> &[SyncMarker] {
    &clip.sync_markers
}

pub fn clip_sync_markers_mut(clip: &mut AnimationClip3D) -> &mut Vec<SyncMarker> {
    &mut clip.sync_markers
}

pub fn clip_root_motion(clip: &AnimationClip3D) -> Option<&RootMotionTrack> {
    clip.root_motion.as_ref()
}

pub fn clip_root_motion_mut(clip: &mut AnimationClip3D) -> &mut Option<RootMotionTrack> {
    &mut clip.root_motion
}

pub fn clip_additive(clip: &AnimationClip3D) -> &AdditiveMode {
    &clip.additive
}

pub fn clip_additive_mut(clip: &mut AnimationClip3D) -> &mut AdditiveMode {
    &mut clip.additive
}

pub fn clip_root_motion_delta(clip: &AnimationClip3D, previous: f32, cursor: f32) -> RootMotionDelta {
    clip.root_motion_delta(previous, cursor)
}

pub fn clip_wrap_time(clip: &AnimationClip3D, time: f32) -> f32 {
    clip.wrap_time(time)
}

pub fn clip_sample(
    clip: &AnimationClip3D,
    time: f32,
    skeleton: &Skeleton3D,
    output: &mut PoseBuffer,
) -> Result<(), ClipStreamError> {
    clip.sample(time, skeleton, output)
}

// ---------------------------------------------------------------------------
// AnimationGraph3D
// ---------------------------------------------------------------------------

pub fn graph_new(
    skeleton_id: AssetId,
    nodes: Vec<GraphNode>,
    parameter_layout: ParameterLayout,
    clip_references: Vec<AssetId>,
    max_concurrent_poses: u8,
    state_size: u32,
    state_metadata: Vec<StateDebugInfo>,
) -> AnimationGraph3D {
    AnimationGraph3D {
        skeleton_id,
        nodes,
        parameter_layout,
        clip_references,
        max_concurrent_poses,
        state_size,
        state_metadata,
    }
}

pub fn graph_skeleton_id(graph: &AnimationGraph3D) -> AssetId {
    graph.skeleton_id
}

pub fn graph_nodes(graph: &AnimationGraph3D) -> &[GraphNode] {
    &graph.nodes
}

pub fn graph_nodes_mut(graph: &mut AnimationGraph3D) -> &mut Vec<GraphNode> {
    &mut graph.nodes
}

pub fn graph_parameter_layout(graph: &AnimationGraph3D) -> &ParameterLayout {
    &graph.parameter_layout
}

pub fn graph_clip_references(graph: &AnimationGraph3D) -> &[AssetId] {
    &graph.clip_references
}

pub fn graph_max_concurrent_poses(graph: &AnimationGraph3D) -> u8 {
    graph.max_concurrent_poses
}

pub fn graph_state_size(graph: &AnimationGraph3D) -> u32 {
    graph.state_size
}

pub fn graph_state_metadata(graph: &AnimationGraph3D) -> &[StateDebugInfo] {
    &graph.state_metadata
}

pub fn graph_revision(graph: &AnimationGraph3D) -> Result<u64, AnimationStateError> {
    graph.revision()
}

// ---------------------------------------------------------------------------
// ParameterLayout
// ---------------------------------------------------------------------------

pub fn parameter_layout_float_names(layout: &ParameterLayout) -> &HashMap<String, u16> {
    &layout.float_names
}

pub fn parameter_layout_float_names_mut(layout: &mut ParameterLayout) -> &mut HashMap<String, u16> {
    &mut layout.float_names
}

pub fn parameter_layout_bool_names(layout: &ParameterLayout) -> &HashMap<String, u16> {
    &layout.bool_names
}

pub fn parameter_layout_bool_names_mut(layout: &mut ParameterLayout) -> &mut HashMap<String, u16> {
    &mut layout.bool_names
}

pub fn parameter_layout_int_names(layout: &ParameterLayout) -> &HashMap<String, u16> {
    &layout.int_names
}

pub fn parameter_layout_int_names_mut(layout: &mut ParameterLayout) -> &mut HashMap<String, u16> {
    &mut layout.int_names
}

pub fn parameter_layout_trigger_names(layout: &ParameterLayout) -> &HashMap<String, u16> {
    &layout.trigger_names
}

pub fn parameter_layout_trigger_names_mut(layout: &mut ParameterLayout) -> &mut HashMap<String, u16> {
    &mut layout.trigger_names
}

pub fn parameter_layout_vec3_names(layout: &ParameterLayout) -> &HashMap<String, u16> {
    &layout.vec3_names
}

pub fn parameter_layout_vec3_names_mut(layout: &mut ParameterLayout) -> &mut HashMap<String, u16> {
    &mut layout.vec3_names
}

pub fn parameter_layout_vec3_defaults(layout: &ParameterLayout) -> &[Vec3] {
    &layout.vec3_defaults
}

pub fn parameter_layout_vec3_defaults_mut(layout: &mut ParameterLayout) -> &mut Vec<Vec3> {
    &mut layout.vec3_defaults
}

pub fn parameter_layout_kind_of(layout: &ParameterLayout, name: &str) -> Option<AnimationParameterKind> {
    layout.kind_of(name)
}

pub fn parameter_layout_float_index(layout: &ParameterLayout, name: &str) -> Option<u16> {
    layout.float_index(name)
}

pub fn parameter_layout_bool_index(layout: &ParameterLayout, name: &str) -> Option<u16> {
    layout.bool_index(name)
}

pub fn parameter_layout_int_index(layout: &ParameterLayout, name: &str) -> Option<u16> {
    layout.int_index(name)
}

pub fn parameter_layout_trigger_index(layout: &ParameterLayout, name: &str) -> Option<u16> {
    layout.trigger_index(name)
}

pub fn parameter_layout_vec3_index(layout: &ParameterLayout, name: &str) -> Option<u16> {
    layout.vec3_index(name)
}

// ---------------------------------------------------------------------------
// Animator3D
// ---------------------------------------------------------------------------

pub fn animator_new(graph_id: AssetId, state_size: u32, layout: &ParameterLayout) -> Animator3D {
    Animator3D::new(graph_id, state_size, layout)
}

pub fn animator_from_graph_handle(graph: Handle<AnimationGraph3D>) -> Animator3D {
    Animator3D::from_graph_handle(graph)
}

pub fn animator_graph_instance(animator: &Animator3D) -> &GraphInstance {
    &animator.graph_instance
}

pub fn animator_graph_instance_mut(animator: &mut Animator3D) -> &mut GraphInstance {
    &mut animator.graph_instance
}

pub fn animator_parameters(animator: &Animator3D) -> &AnimationParameters {
    &animator.parameters
}

pub fn animator_parameters_mut(animator: &mut Animator3D) -> &mut AnimationParameters {
    &mut animator.parameters
}

pub fn animator_parameter_layout(animator: &Animator3D) -> &ParameterLayout {
    &animator.parameter_layout
}

pub fn animator_parameter_layout_mut(animator: &mut Animator3D) -> &mut ParameterLayout {
    &mut animator.parameter_layout
}

pub fn animator_clock_id(animator: &Animator3D) -> ClockId {
    animator.clock
}

pub fn animator_set_clock_id(animator: &mut Animator3D, clock: ClockId) {
    animator.clock = clock;
}

pub fn animator_is_graph_pending(animator: &Animator3D, server: &AssetServer) -> bool {
    animator.is_graph_pending(server)
}

pub fn animator_set_graph_handle(animator: &mut Animator3D, graph: Handle<AnimationGraph3D>) {
    animator.set_graph_handle(graph);
}

pub fn animator_sync_to_graph(animator: &mut Animator3D, graph: &Arc<AnimationGraph3D>) {
    animator.sync_to_graph(graph);
}

pub fn animator_reset_graph_state(animator: &mut Animator3D) {
    animator.reset_graph_state();
}

pub fn animator_montage_instances(animator: &Animator3D) -> &HashMap<String, MontageInstance> {
    animator.montage_instances()
}

pub fn animator_issue_playback(animator: &Animator3D) -> PlaybackHandle {
    animator.issue_playback()
}

pub fn animator_play_montage(
    animator: &mut Animator3D,
    montage: &Montage3D,
    montage_id: AssetId,
    options: MontagePlayOptions,
) -> PlaybackHandle {
    animator.play_loaded_montage(montage, montage_id, options)
}

pub fn animator_play_montage_as(
    animator: &mut Animator3D,
    handle: PlaybackHandle,
    montage: &Montage3D,
    montage_id: AssetId,
    options: MontagePlayOptions,
) {
    animator.play_montage_as(handle, montage, montage_id, options);
}

pub fn animator_playbacks(animator: &Animator3D) -> &PlaybackTable {
    animator.playbacks()
}

pub fn animator_jump_to_montage_section(
    animator: &mut Animator3D,
    handle: PlaybackHandle,
    montage: &Montage3D,
    section: &str,
) -> Result<(), MontageSectionError> {
    animator.jump_loaded_montage_to_section(handle, montage, section)
}

pub fn animator_montage_set_next_section(
    animator: &mut Animator3D,
    handle: PlaybackHandle,
    montage: &Montage3D,
    from: &str,
    to: &str,
) -> Result<(), MontageSectionError> {
    animator.montage_set_next_section(handle, montage, from, to)
}

/// Whether a montage holds the slot of this name. One that is only fading does not.
pub fn animator_is_montage_active(animator: &Animator3D, slot: &str) -> bool {
    animator.holds_slot(slot)
}

pub fn animator_active_montage_id(animator: &Animator3D, handle: PlaybackHandle) -> Option<AssetId> {
    animator.active_montage_id(handle)
}

pub fn animator_outgoing_montages(animator: &Animator3D) -> &[OutgoingMontage] {
    animator.outgoing_montages()
}

pub fn animator_capture_state(animator: &Animator3D) -> Result<AnimatorState, AnimationStateError> {
    animator.capture_state()
}

pub fn animator_restore_state(animator: &mut Animator3D, state: &AnimatorState) -> Result<(), AnimationStateError> {
    animator.restore_state(state)
}

/// The restart mode a C ABI byte names, or `None` for one it does not.
pub fn animation_restart_from_raw(raw: u8) -> Option<AnimationRestart> {
    AnimationRestart::from_raw(raw)
}

/// The sync mode a C ABI byte names, or `None` for one it does not.
pub fn animation_sync_from_raw(raw: u8) -> Option<AnimationSync> {
    AnimationSync::from_raw(raw)
}

/// The seek event mode a C ABI byte names, or `None` for one it does not.
pub fn animation_seek_events_from_raw(raw: u8) -> Option<AnimationSeekEvents> {
    AnimationSeekEvents::from_raw(raw)
}

/// Fade seconds as a state play or follow-on takes them: finite and not negative.
pub fn check_fade_seconds(seconds: f32) -> Result<f32, &'static str> {
    if seconds.is_finite() && seconds >= 0.0 {
        Ok(seconds)
    } else {
        Err("fade must be finite and not negative")
    }
}

/// A state play's options, checked as scripts and the C ABI give them.
pub fn check_play_state(
    fade: AnimationFade,
    restart: AnimationRestart,
    sync: AnimationSync,
    owner: PlaybackOwner,
) -> Result<PlayStateOptions, &'static str> {
    let seconds = check_fade_seconds(fade.seconds)?;
    let curve = fade.curve.validate().map_err(|_| "unknown blend curve")?;
    Ok(PlayStateOptions {
        fade: seconds,
        curve,
        restart,
        sync,
        owner,
    })
}

/// A montage play's options, checked as scripts and the C ABI give them.
pub fn check_play_montage(
    speed: f32,
    owner: PlaybackOwner,
    replacement: SlotReplacement,
    on_owner_exit: PlaybackStop,
) -> Result<MontagePlayOptions, &'static str> {
    if !speed.is_finite() {
        return Err("montage speed must be finite");
    }
    Ok(MontagePlayOptions {
        speed,
        owner,
        replacement,
        on_owner_exit,
    })
}

/// [`check_play_montage`] under the interruption policy authored on `montage`.
pub fn check_play_montage_authored(
    montage: &Montage3D,
    speed: f32,
    owner: PlaybackOwner,
) -> Result<MontagePlayOptions, &'static str> {
    let authored = MontagePlayOptions::authored(montage);
    check_play_montage(speed, owner, authored.replacement, authored.on_owner_exit)
}

/// The root motion a node moved by this frame: its [`RootMotionDelta`], or no
/// motion when it has none.
pub fn root_motion_delta(delta: Option<&RootMotionDelta>) -> RootMotionDelta {
    delta.copied().unwrap_or_default()
}

/// A state seek's normalized time, which must be finite.
pub fn check_seek_state(normalized: f32) -> Result<f32, &'static str> {
    if normalized.is_finite() {
        Ok(normalized)
    } else {
        Err("seek time must be finite")
    }
}

pub fn animator_play_state(
    animator: &mut Animator3D,
    target: StateTarget,
    options: PlayStateOptions,
) -> PlaybackHandle {
    animator.play_state_target(target, options)
}

pub fn animator_play_state_as(
    animator: &mut Animator3D,
    handle: PlaybackHandle,
    target: StateTarget,
    options: PlayStateOptions,
) {
    animator.play_state_as(handle, target, options);
}

pub fn animator_then_state(
    animator: &mut Animator3D,
    predecessor: PlaybackHandle,
    target: StateTarget,
    options: FollowOnOptions,
) -> PlaybackHandle {
    animator.then_state(predecessor, target, options)
}

pub fn animator_then_state_as(
    animator: &mut Animator3D,
    handle: PlaybackHandle,
    predecessor: PlaybackHandle,
    target: StateTarget,
    options: FollowOnOptions,
) {
    animator.then_state_as(handle, predecessor, target, options);
}

pub fn animator_seek_state(
    animator: &mut Animator3D,
    target: StateTarget,
    normalized: f32,
    events: AnimationSeekEvents,
) {
    animator.seek_state_target(target, normalized, events);
}

pub fn animator_set_owned_parameter(animator: &mut Animator3D, owner: PlaybackOwner, name: &str, value: Value) -> bool {
    animator.set_owned_parameter(owner, name, value)
}

// Validation and apply helpers for `checked_write` in `acacia-animation3d-ffi`.

pub fn check_speed(speed: f32) -> Result<f32, &'static str> {
    if speed.is_finite() {
        Ok(speed)
    } else {
        Err("animation speed must be finite")
    }
}

pub fn apply_speed(animator: &mut Animator3D, speed: f32) {
    animator.speed = speed;
}

pub fn apply_update_mode(animator: &mut Animator3D, mode: AnimationUpdateMode) {
    animator.update_mode = mode;
}

pub fn apply_clock(animator: &mut Animator3D, clock: ClockId) {
    animator.clock = clock;
}

pub fn apply_root_motion_mode(animator: &mut Animator3D, mode: RootMotionMode) {
    animator.root_motion_mode = mode;
}

pub fn apply_lod_mode(animator: &mut Animator3D, mode: AnimationLodMode) {
    animator.lod_mode = mode;
}

pub fn apply_lod_level(animator: &mut Animator3D, level: u8) {
    animator.lod_mode = AnimationLodMode::Manual;
    animator.lod_level = level;
}

pub fn check_set_float(animator: &Animator3D, name: &str, value: f32) -> Result<(String, f32), &'static str> {
    if !value.is_finite() {
        return Err("float parameter must be finite");
    }
    if animator.parameter_layout.float_index(name).is_none() {
        return Err("unknown float parameter");
    }
    Ok((name.to_owned(), value))
}

pub fn apply_set_float(animator: &mut Animator3D, (name, value): (String, f32)) {
    animator.parameters.set_float(&animator.parameter_layout, &name, value);
}

pub fn check_set_bool(animator: &Animator3D, name: &str, value: bool) -> Result<(String, bool), &'static str> {
    if animator.parameter_layout.bool_index(name).is_none() {
        return Err("unknown bool parameter");
    }
    Ok((name.to_owned(), value))
}

pub fn apply_set_bool(animator: &mut Animator3D, (name, value): (String, bool)) {
    animator.parameters.set_bool(&animator.parameter_layout, &name, value);
}

pub fn check_set_int(animator: &Animator3D, name: &str, value: i32) -> Result<(String, i32), &'static str> {
    if animator.parameter_layout.int_index(name).is_none() {
        return Err("unknown int parameter");
    }
    Ok((name.to_owned(), value))
}

pub fn apply_set_int(animator: &mut Animator3D, (name, value): (String, i32)) {
    animator.parameters.set_int(&animator.parameter_layout, &name, value);
}

pub fn check_set_trigger(animator: &Animator3D, name: &str) -> Result<String, &'static str> {
    if animator.parameter_layout.trigger_index(name).is_none() {
        return Err("unknown trigger parameter");
    }
    Ok(name.to_owned())
}

pub fn apply_set_trigger(animator: &mut Animator3D, name: String) {
    animator.parameters.set_trigger(&animator.parameter_layout, &name);
}

pub fn check_set_vec3(animator: &Animator3D, name: &str, value: Vec3) -> Result<(String, Vec3), &'static str> {
    if !value.is_finite() {
        return Err("vec3 parameter must be finite");
    }
    if animator.parameter_layout.vec3_index(name).is_none() {
        return Err("unknown vec3 parameter");
    }
    Ok((name.to_owned(), value))
}

pub fn apply_set_vec3(animator: &mut Animator3D, (name, value): (String, Vec3)) {
    animator.parameters.set_vec3(&animator.parameter_layout, &name, value);
}

/// A parameter's value by name and kind, or `None` when the graph declares no
/// parameter of that name and kind.
pub fn animator_get_float(animator: &Animator3D, name: &str) -> Option<f32> {
    animator.float_named(name)
}

pub fn animator_get_bool(animator: &Animator3D, name: &str) -> Option<bool> {
    animator.bool_named(name)
}

pub fn animator_get_int(animator: &Animator3D, name: &str) -> Option<i32> {
    animator.int_named(name)
}

pub fn animator_get_vec3(animator: &Animator3D, name: &str) -> Option<Vec3> {
    animator.vector3_named(name)
}

// ---------------------------------------------------------------------------
// BoneMask
// ---------------------------------------------------------------------------

pub fn bone_mask_from_weights(weights: Vec<f32>) -> BoneMask {
    BoneMask { weights }
}

pub fn bone_mask_new_empty(bone_count: u16) -> BoneMask {
    BoneMask::new_empty(bone_count)
}

pub fn bone_mask_weights_mut(mask: &mut BoneMask) -> &mut Vec<f32> {
    &mut mask.weights
}

// ---------------------------------------------------------------------------
// Montage / MontageSection / SlotReplacement
// ---------------------------------------------------------------------------

pub const fn slot_replacement_from_raw(raw: u8) -> Option<SlotReplacement> {
    SlotReplacement::from_raw(raw)
}

#[allow(clippy::too_many_arguments)]
pub fn montage_new(
    slot: String,
    sections: Vec<MontageSection>,
    duration: f32,
    blend_in: BlendParams,
    blend_out: BlendParams,
    blend_out_trigger: f32,
    root_motion: bool,
    interruption: MontageInterruption,
) -> Montage3D {
    Montage3D {
        slot,
        sections,
        duration,
        blend_in,
        blend_out,
        blend_out_trigger,
        root_motion,
        interruption,
    }
}

pub fn montage_slot(montage: &Montage3D) -> &str {
    &montage.slot
}

pub fn montage_sections(montage: &Montage3D) -> &[MontageSection] {
    &montage.sections
}

pub fn montage_sections_mut(montage: &mut Montage3D) -> &mut Vec<MontageSection> {
    &mut montage.sections
}

pub fn montage_duration(montage: &Montage3D) -> f32 {
    montage.duration
}

pub fn montage_blend_in(montage: &Montage3D) -> BlendParams {
    montage.blend_in
}

pub fn montage_blend_out(montage: &Montage3D) -> BlendParams {
    montage.blend_out
}

pub fn montage_blend_out_trigger(montage: &Montage3D) -> f32 {
    montage.blend_out_trigger
}

pub fn montage_root_motion(montage: &Montage3D) -> bool {
    montage.root_motion
}

pub fn montage_interruption(montage: &Montage3D) -> MontageInterruption {
    montage.interruption
}

pub fn montage_section_new(
    name: String,
    clip: AnimationClipSource,
    clip_start: f32,
    clip_end: f32,
    next_section: Option<String>,
    speed: f32,
    tags: Vec<AnimationTag>,
) -> MontageSection {
    MontageSection {
        name,
        clip,
        clip_start,
        clip_end,
        next_section,
        speed,
        tags,
    }
}

pub fn montage_section_clip(section: &MontageSection) -> AnimationClipSource {
    section.clip
}

pub fn montage_section_clip_start(section: &MontageSection) -> f32 {
    section.clip_start
}

pub fn montage_section_clip_end(section: &MontageSection) -> f32 {
    section.clip_end
}

pub fn montage_section_next_section(section: &MontageSection) -> Option<&str> {
    section.next_section.as_deref()
}

pub fn montage_section_speed(section: &MontageSection) -> f32 {
    section.speed
}

pub fn montage_section_tags(section: &MontageSection) -> &[AnimationTag] {
    &section.tags
}

// ---------------------------------------------------------------------------
// MorphTargetData
// ---------------------------------------------------------------------------

pub fn morph_target_data_new(vertex_count: u32, targets: Vec<MorphTarget>) -> MorphTargetData {
    MorphTargetData { vertex_count, targets }
}

pub fn morph_target_data_vertex_count(data: &MorphTargetData) -> u32 {
    data.vertex_count
}

pub fn morph_target_data_targets(data: &MorphTargetData) -> &[MorphTarget] {
    &data.targets
}

pub fn morph_target_data_targets_mut(data: &mut MorphTargetData) -> &mut Vec<MorphTarget> {
    &mut data.targets
}

pub fn morph_target_data_binding_signature(data: &MorphTargetData) -> u64 {
    data.binding_signature()
}

// ---------------------------------------------------------------------------
// MotionDatabase
// ---------------------------------------------------------------------------

pub fn motion_database_new(schema: MotionFeatureSchema, sample_rate: f32) -> MotionDatabase {
    MotionDatabase::new(schema, sample_rate)
}

pub fn motion_database_schema(db: &MotionDatabase) -> &MotionFeatureSchema {
    &db.schema
}

pub fn motion_database_clips(db: &MotionDatabase) -> &[AnimationClipSource] {
    &db.clips
}

pub fn motion_database_clips_mut(db: &mut MotionDatabase) -> &mut Vec<AnimationClipSource> {
    &mut db.clips
}

pub fn motion_database_features(db: &MotionDatabase) -> &[f32] {
    &db.features
}

pub fn motion_database_features_mut(db: &mut MotionDatabase) -> &mut Vec<f32> {
    &mut db.features
}

pub fn motion_database_clip_times(db: &MotionDatabase) -> &[f32] {
    &db.clip_times
}

pub fn motion_database_clip_times_mut(db: &mut MotionDatabase) -> &mut Vec<f32> {
    &mut db.clip_times
}

pub fn motion_database_tags(db: &MotionDatabase) -> &[TagMask] {
    &db.tags
}

pub fn motion_database_tags_mut(db: &mut MotionDatabase) -> &mut Vec<TagMask> {
    &mut db.tags
}

pub fn motion_database_sample_rate(db: &MotionDatabase) -> f32 {
    db.sample_rate
}

pub fn motion_database_frame_count(db: &MotionDatabase) -> u32 {
    db.frame_count
}

pub fn motion_database_frame_count_mut(db: &mut MotionDatabase) -> &mut u32 {
    &mut db.frame_count
}

pub fn motion_database_frame(db: &MotionDatabase, index: usize) -> Option<&[f32]> {
    db.frame(index)
}

// ---------------------------------------------------------------------------
// RetargetMap
// ---------------------------------------------------------------------------

pub fn retarget_map_source_skeleton(map: &RetargetMap) -> AssetId {
    map.source_skeleton()
}

pub fn retarget_map_target_skeleton(map: &RetargetMap) -> AssetId {
    map.target_skeleton()
}

pub fn retarget_map_bindings(map: &RetargetMap) -> &[RetargetBone] {
    map.bindings()
}

pub fn retarget_map_transfers_root_motion(map: &RetargetMap) -> bool {
    map.transfers_root_motion()
}

pub fn retarget_map_validate_skeletons(
    map: &RetargetMap,
    source: &Skeleton3D,
    target: &Skeleton3D,
) -> Result<(), RetargetError> {
    map.validate_skeletons(source, target)
}

pub fn retarget_map_bind<'a>(
    map: &'a RetargetMap,
    source: &'a Skeleton3D,
    target: &'a Skeleton3D,
) -> Result<RetargetBinding<'a>, RetargetError> {
    map.bind(source, target)
}

// ---------------------------------------------------------------------------
// Skeleton
// ---------------------------------------------------------------------------

pub fn skeleton_new(
    bone_names: Vec<String>,
    parent_indices: Vec<i16>,
    rest_pose: Vec<BoneTransform>,
    inverse_bind_matrices: Vec<Mat4>,
) -> Skeleton3D {
    Skeleton3D::new(bone_names, parent_indices, rest_pose, inverse_bind_matrices)
}

pub fn skeleton_bone_names(skeleton: &Skeleton3D) -> &[String] {
    &skeleton.bone_names
}

pub fn skeleton_bone_names_mut(skeleton: &mut Skeleton3D) -> &mut Vec<String> {
    &mut skeleton.bone_names
}

pub fn skeleton_parent_indices(skeleton: &Skeleton3D) -> &[i16] {
    &skeleton.parent_indices
}

pub fn skeleton_parent_indices_mut(skeleton: &mut Skeleton3D) -> &mut Vec<i16> {
    &mut skeleton.parent_indices
}

pub fn skeleton_rest_pose(skeleton: &Skeleton3D) -> &[BoneTransform] {
    &skeleton.rest_pose
}

pub fn skeleton_rest_pose_mut(skeleton: &mut Skeleton3D) -> &mut Vec<BoneTransform> {
    &mut skeleton.rest_pose
}

pub fn skeleton_inverse_bind_matrices(skeleton: &Skeleton3D) -> &[Mat4] {
    &skeleton.inverse_bind_matrices
}

pub fn skeleton_inverse_bind_matrices_mut(skeleton: &mut Skeleton3D) -> &mut Vec<Mat4> {
    &mut skeleton.inverse_bind_matrices
}

pub fn skeleton_bone_count(skeleton: &Skeleton3D) -> u16 {
    skeleton.bone_count
}

pub fn skeleton_bone_lods(skeleton: &Skeleton3D) -> &[BoneLodLevel] {
    &skeleton.bone_lods
}

pub fn skeleton_bone_lods_mut(skeleton: &mut Skeleton3D) -> &mut Vec<BoneLodLevel> {
    &mut skeleton.bone_lods
}

pub fn skeleton_bone_index(skeleton: &Skeleton3D, name: &str) -> Option<u16> {
    skeleton.bone_index(name)
}

pub fn skeleton_validate_parent_ordering(skeleton: &Skeleton3D) -> bool {
    skeleton.validate_parent_ordering()
}

pub fn skeleton_validate(skeleton: &Skeleton3D) -> Result<(), SkeletonError> {
    skeleton.validate()
}

// ---------------------------------------------------------------------------
// Skin
// ---------------------------------------------------------------------------

pub fn skin_new(skeleton_id: AssetId, influences: SkinInfluences, bind_correction: Vec<Mat4>) -> Skin3D {
    Skin3D {
        skeleton_id,
        influences,
        bind_correction,
    }
}

pub fn skin_skeleton_id(skin: &Skin3D) -> AssetId {
    skin.skeleton_id
}

pub fn skin_influences(skin: &Skin3D) -> &SkinInfluences {
    &skin.influences
}

pub fn skin_bind_correction(skin: &Skin3D) -> &[Mat4] {
    &skin.bind_correction
}

// ---------------------------------------------------------------------------
// AnimationTag / AnimationTagEvent
// ---------------------------------------------------------------------------

pub fn animation_tag_new(name: String, start_time: f32, end_time: f32, payload: TagPayload) -> AnimationTag {
    AnimationTag {
        name,
        start_time,
        end_time,
        payload,
    }
}

pub fn animation_tag_start_time(tag: &AnimationTag) -> f32 {
    tag.start_time
}

pub fn animation_tag_end_time(tag: &AnimationTag) -> f32 {
    tag.end_time
}

pub fn animation_tag_payload(tag: &AnimationTag) -> &TagPayload {
    &tag.payload
}

pub fn tag_event_payload(event: &AnimationTagEvent) -> &TagPayload {
    &event.payload
}
