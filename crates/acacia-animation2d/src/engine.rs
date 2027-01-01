//! Engine-internal API for `acacia-animation2d`.
//!
//! Hosts engine-only constructors, field accessors, and validation/apply
//! primitives used by loaders, editors, FFI bindings, and integration tests
//! without exposing non-script types on [`crate::script`].

use acacia_core::AssetId;
use acacia_loader::{AssetServer, Handle};
use acacia_render2d::sprite_asset::Sprite;

use crate::clip::SpriteAnimationClip;
use acacia_animation_core::{ClipTiming, PlaybackDirection};

#[cfg(feature = "render")]
use acacia_core::ClockId;
#[cfg(feature = "render")]
use acacia_core::playback::{PlaybackHandle, PlaybackTable};

#[cfg(feature = "render")]
use crate::animator::{SpriteAnimator, SpritePlayOptions, SpriteReplacement};

pub fn clip_new(
    frames: Vec<Handle<Sprite>>,
    frame_offsets: Vec<f32>,
    repeat_count: u32,
    direction: PlaybackDirection,
) -> SpriteAnimationClip {
    SpriteAnimationClip {
        frames,
        frame_offsets,
        repeat_count,
        direction,
    }
}

pub fn clip_frames(clip: &SpriteAnimationClip) -> &[Handle<Sprite>] {
    &clip.frames
}

pub fn clip_frame_offsets(clip: &SpriteAnimationClip) -> &[f32] {
    &clip.frame_offsets
}

pub fn clip_repeat_count(clip: &SpriteAnimationClip) -> u32 {
    clip.repeat_count
}

pub fn clip_direction(clip: &SpriteAnimationClip) -> PlaybackDirection {
    clip.direction
}

pub fn clip_traversal_duration(clip: &SpriteAnimationClip) -> f32 {
    clip.traversal_duration()
}

pub fn clip_cycle_duration(clip: &SpriteAnimationClip) -> f32 {
    clip.cycle_duration()
}

pub fn clip_frame_at(clip: &SpriteAnimationClip, time: f32) -> usize {
    clip.frame_at(time)
}

pub fn clip_timing(clip: &SpriteAnimationClip) -> ClipTiming {
    clip.timing()
}

/// The handle an animator plays clip `id` through. It is loaded through
/// `server`, so the asset graph tracks it like every other load, or is a bare
/// handle when the world has no server.
pub fn clip_handle(server: Option<&AssetServer>, id: AssetId) -> Handle<SpriteAnimationClip> {
    match server {
        Some(server) => server.load::<SpriteAnimationClip>(id),
        None => Handle::new(id),
    }
}

#[cfg(feature = "render")]
pub const fn sprite_replacement_from_raw(raw: u8) -> Option<SpriteReplacement> {
    SpriteReplacement::from_raw(raw)
}

#[cfg(feature = "render")]
pub fn animator_new(animation: Handle<SpriteAnimationClip>) -> SpriteAnimator {
    SpriteAnimator::new(animation)
}

#[cfg(feature = "render")]
pub fn animator_animation(animator: &SpriteAnimator) -> &Handle<SpriteAnimationClip> {
    animator.animation()
}

/// The frame `animator` shows, read through its own loader handle: for the
/// image that owns the asset server. `None` while the clip has not loaded.
#[cfg(feature = "render")]
pub fn animator_current_frame(animator: &SpriteAnimator) -> Option<usize> {
    animator.resolved_frame()
}

/// Playback progress in `[0, 1]`, read through the animator's own loader
/// handle: for the image that owns the asset server. `None` while the clip has
/// not loaded or when it has no duration.
#[cfg(feature = "render")]
pub fn animator_progress(animator: &SpriteAnimator) -> Option<f32> {
    animator.resolved_progress()
}

#[cfg(feature = "render")]
pub fn animator_current_sprite(animator: &SpriteAnimator) -> Option<Handle<Sprite>> {
    animator.current_sprite()
}

#[cfg(feature = "render")]
pub fn animator_clock_id(animator: &SpriteAnimator) -> ClockId {
    animator.clock_id()
}

#[cfg(feature = "render")]
pub fn animator_set_clock_id(animator: &mut SpriteAnimator, clock: ClockId) {
    animator.set_clock_id(clock);
}

#[cfg(feature = "render")]
pub fn animator_play(animator: &mut SpriteAnimator, animation: Handle<SpriteAnimationClip>) {
    animator.play_handle(animation);
}

#[cfg(feature = "render")]
pub fn animator_issue_playback(animator: &SpriteAnimator) -> PlaybackHandle {
    animator.issue_playback()
}

#[cfg(feature = "render")]
pub fn animator_play_owned(
    animator: &mut SpriteAnimator,
    animation: Handle<SpriteAnimationClip>,
    options: SpritePlayOptions,
) -> PlaybackHandle {
    animator.play_owned_handle(animation, options)
}

#[cfg(feature = "render")]
pub fn animator_play_owned_as(
    animator: &mut SpriteAnimator,
    handle: PlaybackHandle,
    animation: Handle<SpriteAnimationClip>,
    options: SpritePlayOptions,
) {
    animator.play_owned_as(handle, animation, options);
}

#[cfg(feature = "render")]
pub fn animator_playbacks(animator: &SpriteAnimator) -> &PlaybackTable {
    animator.playbacks()
}

#[cfg(feature = "render")]
pub fn animator_tick(animator: &mut SpriteAnimator, dt: f32) {
    animator.tick(dt);
}

#[cfg(feature = "render")]
pub fn check_speed(speed: f32) -> Result<f32, &'static str> {
    if speed.is_finite() {
        Ok(speed)
    } else {
        Err("sprite animation speed must be finite")
    }
}

#[cfg(feature = "render")]
pub fn apply_speed(animator: &mut SpriteAnimator, speed: f32) {
    animator.set_speed(speed);
}

#[cfg(feature = "render")]
pub fn check_seek(time: f32) -> Result<f32, &'static str> {
    if time.is_finite() {
        Ok(time)
    } else {
        Err("sprite animation seek time must be finite")
    }
}

#[cfg(feature = "render")]
pub fn apply_seek(animator: &mut SpriteAnimator, time: f32) {
    animator.seek(time);
}

#[cfg(feature = "render")]
pub fn check_clock(clock: &str) -> Result<ClockId, &'static str> {
    ClockId::new(clock).map_err(|_| "invalid clock name")
}

#[cfg(feature = "render")]
pub fn apply_clock(animator: &mut SpriteAnimator, clock: ClockId) {
    animator.set_clock_id(clock);
}

#[cfg(feature = "render")]
pub fn apply_pause(animator: &mut SpriteAnimator) {
    animator.pause();
}

#[cfg(feature = "render")]
pub fn apply_resume(animator: &mut SpriteAnimator) {
    animator.resume();
}

pub use crate::engine_skeletal::{
    HAS_PHYSICS_2D, bone_pose_2d_is_finite, bone_pose_2d_to_affine, clip_2d_duration, clip_2d_from_stored,
    clip_2d_handle, clip_2d_name, clip_2d_skeleton_id, skeleton_bone_count, skeleton_bone_index, skeleton_bones,
    skeleton_default_skin, skeleton_from_stored, skeleton_handle, skeleton_ik_constraint_index, skeleton_name,
    skeleton_named_clip, skeleton_named_skin, skeleton_path_constraint_index, skeleton_physics_constraint_index,
    skeleton_slot_count, skeleton_slot_index, skeleton_slots, skeleton_sprite_dependencies,
    skeleton_transform_constraint_index, skin_entries, skin_from_stored, skin_handle, skin_name, skin_skeleton_id,
    skin_sprite_dependencies, track_mix_blend_from_raw,
};
#[cfg(feature = "render")]
pub use crate::engine_skeletal::{
    animator_2d_bind_runtime_skin, animator_2d_bone_count, animator_2d_bone_index, animator_2d_bone_local_pose,
    animator_2d_bone_world_pose, animator_2d_clip, animator_2d_clock_id, animator_2d_hit_test_bounding_box,
    animator_2d_is_tag_active_named, animator_2d_issue_playback, animator_2d_loop_mode, animator_2d_new,
    animator_2d_play_track_owned_as, animator_2d_playbacks, animator_2d_pose, animator_2d_pose_mut,
    animator_2d_runtime_skin, animator_2d_sample_point_attachment, animator_2d_set_clip, animator_2d_set_empty_track,
    animator_2d_set_loop_mode, animator_2d_set_runtime_skin, animator_2d_set_skeleton, animator_2d_set_skin,
    animator_2d_skeleton, animator_2d_skin, animator_2d_slot_count, animator_2d_slot_index,
    animator_2d_then_empty_track_as, animator_2d_then_track_owned_as, apply_animator_2d_auto_play,
    apply_animator_2d_bone_local_override, apply_animator_2d_clock, apply_animator_2d_flip_x, apply_animator_2d_flip_y,
    apply_animator_2d_ik_mix, apply_animator_2d_mix, apply_animator_2d_path_constraint_mix,
    apply_animator_2d_path_constraint_position, apply_animator_2d_physics_constraint_mix,
    apply_animator_2d_physics_rotate, apply_animator_2d_physics_translate, apply_animator_2d_reset_physics,
    apply_animator_2d_seek_track, apply_animator_2d_slot_attachment, apply_animator_2d_speed,
    apply_animator_2d_track_alpha, apply_animator_2d_track_speed, apply_animator_2d_transform_constraint_mix,
    apply_animator_2d_update_mode, apply_ragdoll_2d_transition, apply_ragdoll_mapping_2d_blend_duration,
    apply_ragdoll_mapping_2d_bones, apply_ragdoll_mapping_2d_mode, apply_ragdoll_mapping_2d_recovery_root_bone,
    apply_skeleton_collider_attachment_override, apply_skeleton_collider_is_trigger, apply_skeleton_collider_slot_name,
    apply_skeleton_collider_source, apply_skeleton_renderer_color, apply_skeleton_renderer_dark_color,
    apply_skeleton_renderer_fill, apply_skeleton_renderer_premultiplied_alpha, apply_skeleton_renderer_separator_slots,
    apply_skeleton_renderer_slot_tint, apply_skeleton_renderer_sort_layer, apply_skeleton_renderer_sort_order,
    apply_skeleton_renderer_texture_override, apply_skeleton_renderer_visible,
    apply_skeleton_shadow_caster_source_slot, apply_socket_attachment_2d_bone_name,
    apply_socket_attachment_2d_local_offset, apply_socket_attachment_2d_offset_position,
    apply_socket_attachment_2d_offset_rotation, apply_socket_attachment_2d_offset_scale,
    apply_socket_attachment_2d_slot_name, apply_socket_attachment_2d_source,
    apply_transform_animation_target_2d_bone_index, apply_transform_animation_target_2d_import_scale,
    check_animator_2d_bone_index, check_animator_2d_bone_pose, check_animator_2d_constraint_index,
    check_animator_2d_fade, check_animator_2d_ik_params, check_animator_2d_slot_index, check_animator_2d_speed,
    check_animator_2d_speed_err, check_animator_2d_track, check_animator_2d_unit_vec2, check_animator_2d_unit_weight,
    check_finite_f32, check_finite_vec2, check_node_pose_2d, check_non_negative_finite_f32, check_optional_unit_color,
    check_ragdoll_2d_animator, check_ragdoll_2d_transition, check_ragdoll_bone_weight,
    check_skeleton_renderer_separator_slots, check_skeleton_renderer_slot_tint, check_track_play_options,
    check_unit_color, ragdoll_2d_state, ragdoll_mapping_2d_validate, ragdoll_mode_2d_from_raw,
};

#[cfg(feature = "render")]
pub use crate::renderer::{
    Animator2DAssetIdBuckets, SkeletonBoneGuide2D, SkeletonGuideGeometry2D, collect_animator_2d_asset_ids,
    collect_skeleton_2d_guides, pick_skeleton_2d_at,
};

#[cfg(feature = "render")]
pub use crate::engine_graph::{
    animator_2d_active_montage_id, animator_2d_bool_named, animator_2d_float_named, animator_2d_int_named,
    animator_2d_is_graph_pending, animator_2d_is_montage_active, animator_2d_is_tag_active,
    animator_2d_jump_to_montage_section, animator_2d_montage_set_next_section, animator_2d_parameter_layout,
    animator_2d_play_montage, animator_2d_play_montage_as, animator_2d_play_state, animator_2d_play_state_as,
    animator_2d_reset_graph_state, animator_2d_seek_state, animator_2d_set_graph_handle,
    animator_2d_set_owned_parameter, animator_2d_then_state, animator_2d_then_state_as, apply_animator_2d_set_bool,
    apply_animator_2d_set_float, apply_animator_2d_set_int, apply_animator_2d_set_trigger, check_animator_2d_set_bool,
    check_animator_2d_set_float, check_animator_2d_set_int, check_animator_2d_set_trigger, check_play_montage_2d,
    check_play_montage_2d_authored, graph_2d_parameter_layout,
};
pub use crate::engine_graph::{
    graph_2d_handle, graph_2d_revision, montage_2d_duration, montage_2d_handle, montage_2d_section_next_section,
    montage_2d_sections, montage_2d_slot,
};

#[cfg(test)]
#[path = "tests/engine.rs"]
mod tests;
