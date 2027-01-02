//! Engine-internal graph and montage helpers (`check_*` / `apply_*`, asset
//! handles, and runtime hooks) for `acacia-animation2d-ffi` and
//! `acacia-behavior-animation`.

use acacia_core::AssetId;
use acacia_loader::{AssetServer, Handle};

use crate::graph::AnimationGraph2D;
#[cfg(feature = "render")]
use crate::montage::MontagePlayOptions2D;
use crate::montage::{Montage2D, MontageSection2D};

pub fn montage_2d_slot(montage: &Montage2D) -> &str {
    montage.slot_name()
}

pub fn montage_2d_sections(montage: &Montage2D) -> &[MontageSection2D] {
    montage.sections()
}

pub fn montage_2d_section_next_section(section: &MontageSection2D) -> Option<&str> {
    section.next_section.as_deref()
}

pub fn montage_2d_duration(montage: &Montage2D) -> f32 {
    montage.duration
}

pub fn graph_2d_revision(graph: &AnimationGraph2D) -> Option<u64> {
    graph.revision()
}

#[cfg(feature = "render")]
use acacia_animation_core::{
    AnimationParameterName, AnimationSeekEvents, FollowOnOptions, MontageSectionError, ParameterLayout,
    PlayStateOptions, SlotReplacement, StateTarget,
};
#[cfg(feature = "render")]
use acacia_core::playback::{PlaybackHandle, PlaybackOwner, PlaybackStop};
#[cfg(feature = "render")]
use acacia_value::Value;

#[cfg(feature = "render")]
use crate::skeletal_animator::Animator2D;

pub fn graph_2d_handle(server: Option<&AssetServer>, id: AssetId) -> Handle<AnimationGraph2D> {
    if id == AssetId::NIL {
        return Handle::new(AssetId::NIL);
    }
    match server {
        Some(server) => server.load::<AnimationGraph2D>(id),
        None => Handle::new(id),
    }
}

pub fn montage_2d_handle(server: Option<&AssetServer>, id: AssetId) -> Handle<Montage2D> {
    if id == AssetId::NIL {
        return Handle::new(AssetId::NIL);
    }
    match server {
        Some(server) => server.load::<Montage2D>(id),
        None => Handle::new(id),
    }
}

#[cfg(feature = "render")]
pub fn animator_2d_set_graph_handle(animator: &mut Animator2D, graph: Handle<AnimationGraph2D>) {
    animator.set_graph_handle(graph);
}

#[cfg(feature = "render")]
pub fn animator_2d_reset_graph_state(animator: &mut Animator2D) {
    animator.reset_graph_state();
}

#[cfg(feature = "render")]
pub fn graph_2d_parameter_layout(graph: &AnimationGraph2D) -> &acacia_animation_core::ParameterLayout {
    &graph.parameter_layout
}

#[cfg(feature = "render")]
pub fn animator_2d_parameter_layout(animator: &Animator2D) -> &ParameterLayout {
    animator.parameter_layout()
}

#[cfg(feature = "render")]
pub fn animator_2d_is_graph_pending(animator: &Animator2D, server: &AssetServer) -> bool {
    animator.is_graph_pending(server)
}

#[cfg(feature = "render")]
pub fn animator_2d_float_named(animator: &Animator2D, name: AnimationParameterName) -> Option<f32> {
    animator.float_named(name)
}

#[cfg(feature = "render")]
pub fn animator_2d_bool_named(animator: &Animator2D, name: AnimationParameterName) -> Option<bool> {
    animator.bool_named(name)
}

#[cfg(feature = "render")]
pub fn animator_2d_int_named(animator: &Animator2D, name: AnimationParameterName) -> Option<i32> {
    animator.int_named(name)
}

#[cfg(feature = "render")]
pub fn check_animator_2d_set_float(
    animator: &Animator2D,
    name: AnimationParameterName,
    value: f32,
) -> Result<(AnimationParameterName, f32), &'static str> {
    if !value.is_finite() {
        return Err("float animation parameter value must be finite");
    }
    if animator.parameter_layout.float_index(name).is_none() {
        return Err("unknown float animation parameter");
    }
    Ok((name, value))
}

#[cfg(feature = "render")]
pub fn apply_animator_2d_set_float(animator: &mut Animator2D, (name, value): (AnimationParameterName, f32)) {
    if let Some(index) = animator.parameter_layout.float_index(name) {
        animator.parameters.set_float_at(index, value);
        animator.pose_dirty = true;
    }
}

#[cfg(feature = "render")]
pub fn check_animator_2d_set_bool(
    animator: &Animator2D,
    name: AnimationParameterName,
    value: bool,
) -> Result<(AnimationParameterName, bool), &'static str> {
    if animator.parameter_layout.bool_index(name).is_none() {
        return Err("unknown bool animation parameter");
    }
    Ok((name, value))
}

#[cfg(feature = "render")]
pub fn apply_animator_2d_set_bool(animator: &mut Animator2D, (name, value): (AnimationParameterName, bool)) {
    if let Some(index) = animator.parameter_layout.bool_index(name) {
        animator.parameters.set_bool_at(index, value);
        animator.pose_dirty = true;
    }
}

#[cfg(feature = "render")]
pub fn check_animator_2d_set_int(
    animator: &Animator2D,
    name: AnimationParameterName,
    value: i32,
) -> Result<(AnimationParameterName, i32), &'static str> {
    if animator.parameter_layout.int_index(name).is_none() {
        return Err("unknown int animation parameter");
    }
    Ok((name, value))
}

#[cfg(feature = "render")]
pub fn apply_animator_2d_set_int(animator: &mut Animator2D, (name, value): (AnimationParameterName, i32)) {
    if let Some(index) = animator.parameter_layout.int_index(name) {
        animator.parameters.set_int_at(index, value);
        animator.pose_dirty = true;
    }
}

#[cfg(feature = "render")]
pub fn check_animator_2d_set_trigger(
    animator: &Animator2D,
    name: AnimationParameterName,
) -> Result<AnimationParameterName, &'static str> {
    if animator.parameter_layout.trigger_index(name).is_none() {
        return Err("unknown trigger animation parameter");
    }
    Ok(name)
}

#[cfg(feature = "render")]
pub fn apply_animator_2d_set_trigger(animator: &mut Animator2D, name: AnimationParameterName) {
    if let Some(index) = animator.parameter_layout.trigger_index(name) {
        animator.parameters.set_trigger_at(index);
        animator.pose_dirty = true;
    }
}

#[cfg(feature = "render")]
pub fn animator_2d_set_owned_parameter(
    animator: &mut Animator2D,
    owner: PlaybackOwner,
    name: &str,
    value: Value,
) -> bool {
    animator.set_owned_parameter(owner, name, value)
}

#[cfg(feature = "render")]
pub fn animator_2d_play_state(
    animator: &mut Animator2D,
    target: StateTarget,
    options: PlayStateOptions,
) -> PlaybackHandle {
    animator.play_state_target(target, options)
}

#[cfg(feature = "render")]
pub fn animator_2d_play_state_as(
    animator: &mut Animator2D,
    handle: PlaybackHandle,
    target: StateTarget,
    options: PlayStateOptions,
) {
    animator.play_state_as(handle, target, options);
}

#[cfg(feature = "render")]
pub fn animator_2d_then_state(
    animator: &mut Animator2D,
    predecessor: PlaybackHandle,
    target: StateTarget,
    options: FollowOnOptions,
) -> PlaybackHandle {
    animator.then_state(predecessor, target, options)
}

#[cfg(feature = "render")]
pub fn animator_2d_then_state_as(
    animator: &mut Animator2D,
    handle: PlaybackHandle,
    predecessor: PlaybackHandle,
    target: StateTarget,
    options: FollowOnOptions,
) {
    animator.then_state_as(handle, predecessor, target, options);
}

#[cfg(feature = "render")]
pub fn animator_2d_seek_state(
    animator: &mut Animator2D,
    target: StateTarget,
    normalized: f32,
    events: AnimationSeekEvents,
) {
    animator.seek_state_target(target, normalized, events);
}

#[cfg(feature = "render")]
pub fn check_play_montage_2d(
    speed: f32,
    owner: PlaybackOwner,
    replacement: SlotReplacement,
    on_owner_exit: PlaybackStop,
) -> Result<MontagePlayOptions2D, acacia_animation_core::AnimationPlayError> {
    Ok(MontagePlayOptions2D {
        speed: acacia_animation_core::engine::check_montage_speed(speed)?,
        owner,
        replacement,
        on_owner_exit,
    })
}

#[cfg(feature = "render")]
pub fn check_play_montage_2d_authored(
    montage: &Montage2D,
    speed: f32,
    owner: PlaybackOwner,
) -> Result<MontagePlayOptions2D, acacia_animation_core::AnimationPlayError> {
    let interruption = montage.interruption();
    check_play_montage_2d(speed, owner, interruption.replacement, interruption.on_owner_exit)
}

#[cfg(feature = "render")]
pub fn animator_2d_play_montage(
    animator: &mut Animator2D,
    montage: &Montage2D,
    montage_id: AssetId,
    options: MontagePlayOptions2D,
) -> PlaybackHandle {
    animator.play_loaded_montage(montage, montage_id, options)
}

#[cfg(feature = "render")]
pub fn animator_2d_play_montage_as(
    animator: &mut Animator2D,
    handle: PlaybackHandle,
    montage: &Montage2D,
    montage_id: AssetId,
    options: MontagePlayOptions2D,
) {
    animator.play_montage_as(handle, montage, montage_id, options);
}

#[cfg(feature = "render")]
pub fn animator_2d_is_montage_active(animator: &Animator2D, slot: &str) -> bool {
    animator.holds_montage_slot(slot)
}

#[cfg(feature = "render")]
pub fn animator_2d_is_tag_active(animator: &Animator2D, name: &str) -> bool {
    animator.is_tag_active_named(name)
}

#[cfg(feature = "render")]
pub fn animator_2d_active_montage_id(animator: &Animator2D, handle: PlaybackHandle) -> Option<AssetId> {
    animator.active_montage_id(handle)
}

#[cfg(feature = "render")]
pub fn animator_2d_jump_to_montage_section(
    animator: &mut Animator2D,
    handle: PlaybackHandle,
    montage: &Montage2D,
    section: &str,
) -> Result<(), MontageSectionError> {
    animator.jump_loaded_montage_to_section(handle, montage, section)
}

#[cfg(feature = "render")]
pub fn animator_2d_montage_set_next_section(
    animator: &mut Animator2D,
    handle: PlaybackHandle,
    montage: &Montage2D,
    from: &str,
    to: &str,
) -> Result<(), MontageSectionError> {
    animator.montage_set_next_section(handle, montage, from, to)
}
