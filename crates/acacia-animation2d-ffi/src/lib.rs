//! FFI exports for 2D animation components (`SpriteAnimator`, `Animator2D`,
//! `SkeletonRenderer`, `SkeletonShadowCaster`, `SocketAttachment2D`,
//! `TransformAnimationTarget2D`, `SkeletonCollider`, `RagdollMapping2D`),
//! `Skeleton2D`/`AnimationClip2D` asset queries, and `RuntimeSkin2D`.

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;

pub(crate) const SPRITE_ANIMATOR_OVERLAY: &str = "acacia.animation2d.sprite_animator";
pub(crate) const MISSING_SPRITE_ANIMATOR: &str = "entity has no SpriteAnimator";

mod ffi_helpers;

mod playback;
pub use playback::{
    acacia_sprite_animator_pause, acacia_sprite_animator_play, acacia_sprite_animator_resume,
    acacia_sprite_animator_seek, acacia_sprite_animator_set_clock, acacia_sprite_animator_set_speed,
};

mod queries;
pub use queries::{
    acacia_sprite_animator_current_frame, acacia_sprite_animator_get_clock, acacia_sprite_animator_is_playing,
    acacia_sprite_animator_just_finished, acacia_sprite_animator_progress, acacia_sprite_animator_speed,
    acacia_sprite_animator_time,
};

mod owned;
pub(crate) use owned::write_play_owned;
pub use owned::{
    acacia_sprite_animator_play_owned, acacia_sprite_animator_query_playback, acacia_sprite_animator_release_playback,
    acacia_sprite_animator_release_playback_owner, acacia_sprite_animator_stop_playback,
};

mod assets2d;
pub use assets2d::{
    acacia_animation_clip2d_duration, acacia_skeleton2d_asset_bone_count, acacia_skeleton2d_asset_get_bone_index,
    acacia_skeleton2d_asset_get_clip, acacia_skeleton2d_asset_get_ik_constraint_index,
    acacia_skeleton2d_asset_get_path_constraint_index, acacia_skeleton2d_asset_get_physics_constraint_index,
    acacia_skeleton2d_asset_get_skin, acacia_skeleton2d_asset_get_slot_index,
    acacia_skeleton2d_asset_get_transform_constraint_index, acacia_skeleton2d_asset_slot_count,
};

mod refusal;
mod runtime_skin2d;
pub use runtime_skin2d::{
    acacia_runtime_skin2d_add_skin, acacia_runtime_skin2d_clear, acacia_runtime_skin2d_copy_slot_entry,
    acacia_runtime_skin2d_create, acacia_runtime_skin2d_finalize, acacia_runtime_skin2d_release,
    acacia_runtime_skin2d_remove_slot_entry,
};

mod animator2d;
mod animator2d_access;
pub use animator2d::{
    acacia_animator2d_capture_checkpoint, acacia_animator2d_clear_skin, acacia_animator2d_get_auto_play,
    acacia_animator2d_get_clock, acacia_animator2d_get_flip_x, acacia_animator2d_get_flip_y,
    acacia_animator2d_get_speed, acacia_animator2d_get_update_mode, acacia_animator2d_is_tag_active,
    acacia_animator2d_ragdoll_state, acacia_animator2d_ragdoll_transition, acacia_animator2d_set_auto_play,
    acacia_animator2d_set_clip, acacia_animator2d_set_clock, acacia_animator2d_set_flip_x,
    acacia_animator2d_set_flip_y, acacia_animator2d_set_runtime_skin, acacia_animator2d_set_skeleton,
    acacia_animator2d_set_skin, acacia_animator2d_set_speed, acacia_animator2d_set_update_mode,
    acacia_skeleton2d_bone_count, acacia_skeleton2d_get_bone_index, acacia_skeleton2d_get_slot_index,
    acacia_skeleton2d_slot_count,
};

mod animator2d_tracks;
pub use animator2d_tracks::{
    acacia_animator2d_clear_track, acacia_animator2d_clear_tracks, acacia_animator2d_get_track_alpha,
    acacia_animator2d_get_track_playback, acacia_animator2d_get_track_speed, acacia_animator2d_get_track_time,
    acacia_animator2d_play_track, acacia_animator2d_play_track_options, acacia_animator2d_query_playback,
    acacia_animator2d_release_playback, acacia_animator2d_release_playback_owner, acacia_animator2d_seek_track,
    acacia_animator2d_set_empty_track, acacia_animator2d_set_mix, acacia_animator2d_set_track_alpha,
    acacia_animator2d_set_track_speed, acacia_animator2d_stop_playback, acacia_animator2d_then_empty_track,
    acacia_animator2d_then_track,
};

mod animator2d_graph;
pub use animator2d_graph::{
    acacia_animation_graph2d_parameter_kind, acacia_animator2d_get_bool, acacia_animator2d_get_float,
    acacia_animator2d_get_int, acacia_animator2d_graph, acacia_animator2d_parameter_kind, acacia_animator2d_play_state,
    acacia_animator2d_seek_state, acacia_animator2d_set_bool, acacia_animator2d_set_float, acacia_animator2d_set_graph,
    acacia_animator2d_set_int, acacia_animator2d_set_owned_bool, acacia_animator2d_set_owned_float,
    acacia_animator2d_set_owned_int, acacia_animator2d_set_trigger, acacia_animator2d_then_state,
};

mod animator2d_montage;
pub use animator2d_montage::{
    acacia_animator2d_is_montage_active, acacia_animator2d_montage_jump, acacia_animator2d_play_montage,
    acacia_animator2d_play_montage_authored,
};

mod animator2d_pose;
pub use animator2d_pose::{
    acacia_animator2d_clear_bone_override, acacia_animator2d_clear_bone_overrides, acacia_animator2d_clear_ik_override,
    acacia_animator2d_clear_path_constraint_override, acacia_animator2d_clear_physics_constraint_override,
    acacia_animator2d_clear_slot_attachment_override, acacia_animator2d_clear_slot_attachment_overrides,
    acacia_animator2d_clear_transform_constraint_override, acacia_animator2d_get_bone_local_pose,
    acacia_animator2d_get_bone_world_pose, acacia_animator2d_hit_test_bounding_box, acacia_animator2d_physics_rotate,
    acacia_animator2d_physics_translate, acacia_animator2d_reset_physics, acacia_animator2d_sample_point_attachment,
    acacia_animator2d_set_bone_local_override, acacia_animator2d_set_ik_mix, acacia_animator2d_set_path_constraint_mix,
    acacia_animator2d_set_path_constraint_position, acacia_animator2d_set_physics_constraint_mix,
    acacia_animator2d_set_slot_attachment, acacia_animator2d_set_transform_constraint_mix,
};

mod skeleton_renderer;
pub use skeleton_renderer::{
    acacia_skeleton_renderer_clear_slot_tint_override, acacia_skeleton_renderer_clear_slot_tint_overrides,
    acacia_skeleton_renderer_get_color, acacia_skeleton_renderer_get_dark_color, acacia_skeleton_renderer_get_fill,
    acacia_skeleton_renderer_get_premultiplied_alpha, acacia_skeleton_renderer_get_separator_slots,
    acacia_skeleton_renderer_get_slot_tint_override, acacia_skeleton_renderer_get_sort_layer,
    acacia_skeleton_renderer_get_sort_order, acacia_skeleton_renderer_get_texture_override,
    acacia_skeleton_renderer_get_visible, acacia_skeleton_renderer_set_color, acacia_skeleton_renderer_set_dark_color,
    acacia_skeleton_renderer_set_fill, acacia_skeleton_renderer_set_premultiplied_alpha,
    acacia_skeleton_renderer_set_separator_slots, acacia_skeleton_renderer_set_slot_tint_override,
    acacia_skeleton_renderer_set_sort_layer, acacia_skeleton_renderer_set_sort_order,
    acacia_skeleton_renderer_set_texture_override, acacia_skeleton_renderer_set_visible,
};

mod components2d;
pub use components2d::{
    acacia_ragdoll_mapping2d_bone_count, acacia_ragdoll_mapping2d_clear_bones,
    acacia_ragdoll_mapping2d_get_blend_duration, acacia_ragdoll_mapping2d_get_blend_weight,
    acacia_ragdoll_mapping2d_get_bone, acacia_ragdoll_mapping2d_get_mode, acacia_ragdoll_mapping2d_get_phase,
    acacia_ragdoll_mapping2d_get_recovery_root_bone, acacia_ragdoll_mapping2d_push_bone,
    acacia_ragdoll_mapping2d_set_blend_duration, acacia_ragdoll_mapping2d_set_mode,
    acacia_ragdoll_mapping2d_set_recovery_root_bone, acacia_skeleton_collider_get_attachment_override,
    acacia_skeleton_collider_get_is_trigger, acacia_skeleton_collider_get_slot_name,
    acacia_skeleton_collider_get_source, acacia_skeleton_collider_set_attachment_override,
    acacia_skeleton_collider_set_is_trigger, acacia_skeleton_collider_set_slot_name,
    acacia_skeleton_collider_set_source, acacia_skeleton_shadow_caster_get_source_slot,
    acacia_skeleton_shadow_caster_set_source_slot, acacia_socket_attachment2d_get_bone_name,
    acacia_socket_attachment2d_get_offset_position, acacia_socket_attachment2d_get_offset_rotation,
    acacia_socket_attachment2d_get_offset_scale, acacia_socket_attachment2d_get_slot_name,
    acacia_socket_attachment2d_get_source, acacia_socket_attachment2d_set_bone_name,
    acacia_socket_attachment2d_set_offset_position, acacia_socket_attachment2d_set_offset_rotation,
    acacia_socket_attachment2d_set_offset_scale, acacia_socket_attachment2d_set_slot_name,
    acacia_socket_attachment2d_set_source, acacia_transform_animation_target2d_get_bone_index,
    acacia_transform_animation_target2d_get_import_scale, acacia_transform_animation_target2d_set_bone_index,
    acacia_transform_animation_target2d_set_import_scale,
};

#[cfg(test)]
#[path = "tests/mod.rs"]
mod tests;

pub mod commands;
mod registration;
pub use registration::register;

acacia_scripting_core::domain_ffi_exports! {
    domain: "acacia-animation2d-ffi",
    exports: [
        acacia_sprite_animator_play_owned,
        acacia_sprite_animator_stop_playback,
        acacia_sprite_animator_query_playback,
        acacia_sprite_animator_release_playback,
        acacia_sprite_animator_release_playback_owner,
        acacia_sprite_animator_play,
        acacia_sprite_animator_pause,
        acacia_sprite_animator_resume,
        acacia_sprite_animator_set_speed,
        acacia_sprite_animator_get_clock,
        acacia_sprite_animator_set_clock,
        acacia_sprite_animator_just_finished,
        acacia_sprite_animator_current_frame,
        acacia_sprite_animator_seek,
        acacia_sprite_animator_is_playing,
        acacia_sprite_animator_time,
        acacia_sprite_animator_progress,
        acacia_sprite_animator_speed,
        acacia_animation_clip2d_duration,
        acacia_skeleton2d_asset_bone_count,
        acacia_skeleton2d_asset_slot_count,
        acacia_skeleton2d_asset_get_bone_index,
        acacia_skeleton2d_asset_get_slot_index,
        acacia_skeleton2d_asset_get_ik_constraint_index,
        acacia_skeleton2d_asset_get_transform_constraint_index,
        acacia_skeleton2d_asset_get_path_constraint_index,
        acacia_skeleton2d_asset_get_physics_constraint_index,
        acacia_skeleton2d_asset_get_clip,
        acacia_skeleton2d_asset_get_skin,
        acacia_runtime_skin2d_create,
        acacia_runtime_skin2d_add_skin,
        acacia_runtime_skin2d_copy_slot_entry,
        acacia_runtime_skin2d_remove_slot_entry,
        acacia_runtime_skin2d_clear,
        acacia_runtime_skin2d_release,
        acacia_runtime_skin2d_finalize,
        acacia_animator2d_set_skeleton,
        acacia_animator2d_set_skin,
        acacia_animator2d_set_runtime_skin,
        acacia_animator2d_clear_skin,
        acacia_animator2d_set_clip,
        acacia_animator2d_get_auto_play,
        acacia_animator2d_set_auto_play,
        acacia_animator2d_get_speed,
        acacia_animator2d_set_speed,
        acacia_animator2d_get_update_mode,
        acacia_animator2d_set_update_mode,
        acacia_animator2d_get_clock,
        acacia_animator2d_set_clock,
        acacia_animator2d_get_flip_x,
        acacia_animator2d_set_flip_x,
        acacia_animator2d_get_flip_y,
        acacia_animator2d_set_flip_y,
        acacia_animator2d_play_track,
        acacia_animator2d_play_track_options,
        acacia_animator2d_then_track,
        acacia_animator2d_then_empty_track,
        acacia_animator2d_set_mix,
        acacia_animator2d_set_empty_track,
        acacia_animator2d_clear_track,
        acacia_animator2d_clear_tracks,
        acacia_animator2d_get_track_playback,
        acacia_animator2d_get_track_alpha,
        acacia_animator2d_set_track_alpha,
        acacia_animator2d_get_track_speed,
        acacia_animator2d_set_track_speed,
        acacia_animator2d_get_track_time,
        acacia_animator2d_seek_track,
        acacia_animator2d_stop_playback,
        acacia_animator2d_query_playback,
        acacia_animator2d_release_playback,
        acacia_animator2d_release_playback_owner,
        acacia_animator2d_is_tag_active,
        acacia_animator2d_capture_checkpoint,
        acacia_skeleton2d_bone_count,
        acacia_skeleton2d_get_bone_index,
        acacia_skeleton2d_slot_count,
        acacia_skeleton2d_get_slot_index,
        acacia_animator2d_set_slot_attachment,
        acacia_animator2d_clear_slot_attachment_override,
        acacia_animator2d_clear_slot_attachment_overrides,
        acacia_animator2d_get_bone_local_pose,
        acacia_animator2d_get_bone_world_pose,
        acacia_animator2d_set_bone_local_override,
        acacia_animator2d_clear_bone_override,
        acacia_animator2d_clear_bone_overrides,
        acacia_animator2d_sample_point_attachment,
        acacia_animator2d_hit_test_bounding_box,
        acacia_animator2d_set_ik_mix,
        acacia_animator2d_clear_ik_override,
        acacia_animator2d_set_transform_constraint_mix,
        acacia_animator2d_clear_transform_constraint_override,
        acacia_animator2d_set_path_constraint_position,
        acacia_animator2d_set_path_constraint_mix,
        acacia_animator2d_clear_path_constraint_override,
        acacia_animator2d_set_physics_constraint_mix,
        acacia_animator2d_clear_physics_constraint_override,
        acacia_animator2d_physics_translate,
        acacia_animator2d_physics_rotate,
        acacia_animator2d_reset_physics,
        acacia_animator2d_ragdoll_transition,
        acacia_animator2d_ragdoll_state,
        acacia_animator2d_set_graph,
        acacia_animator2d_graph,
        acacia_animator2d_set_float,
        acacia_animator2d_set_bool,
        acacia_animator2d_set_int,
        acacia_animator2d_set_trigger,
        acacia_animation_graph2d_parameter_kind,
        acacia_animator2d_parameter_kind,
        acacia_animator2d_get_float,
        acacia_animator2d_get_bool,
        acacia_animator2d_get_int,
        acacia_animator2d_set_owned_float,
        acacia_animator2d_set_owned_bool,
        acacia_animator2d_set_owned_int,
        acacia_animator2d_play_state,
        acacia_animator2d_then_state,
        acacia_animator2d_seek_state,
        acacia_animator2d_play_montage,
        acacia_animator2d_play_montage_authored,
        acacia_animator2d_is_montage_active,
        acacia_animator2d_montage_jump,
        acacia_skeleton_renderer_get_color,
        acacia_skeleton_renderer_set_color,
        acacia_skeleton_renderer_get_dark_color,
        acacia_skeleton_renderer_set_dark_color,
        acacia_skeleton_renderer_get_fill,
        acacia_skeleton_renderer_set_fill,
        acacia_skeleton_renderer_get_sort_layer,
        acacia_skeleton_renderer_set_sort_layer,
        acacia_skeleton_renderer_get_sort_order,
        acacia_skeleton_renderer_set_sort_order,
        acacia_skeleton_renderer_get_visible,
        acacia_skeleton_renderer_set_visible,
        acacia_skeleton_renderer_get_premultiplied_alpha,
        acacia_skeleton_renderer_set_premultiplied_alpha,
        acacia_skeleton_renderer_get_texture_override,
        acacia_skeleton_renderer_set_texture_override,
        acacia_skeleton_renderer_get_slot_tint_override,
        acacia_skeleton_renderer_set_slot_tint_override,
        acacia_skeleton_renderer_clear_slot_tint_override,
        acacia_skeleton_renderer_clear_slot_tint_overrides,
        acacia_skeleton_renderer_get_separator_slots,
        acacia_skeleton_renderer_set_separator_slots,
        acacia_skeleton_shadow_caster_get_source_slot,
        acacia_skeleton_shadow_caster_set_source_slot,
        acacia_socket_attachment2d_get_source,
        acacia_socket_attachment2d_set_source,
        acacia_socket_attachment2d_get_bone_name,
        acacia_socket_attachment2d_set_bone_name,
        acacia_socket_attachment2d_get_slot_name,
        acacia_socket_attachment2d_set_slot_name,
        acacia_socket_attachment2d_get_offset_position,
        acacia_socket_attachment2d_set_offset_position,
        acacia_socket_attachment2d_get_offset_rotation,
        acacia_socket_attachment2d_set_offset_rotation,
        acacia_socket_attachment2d_get_offset_scale,
        acacia_socket_attachment2d_set_offset_scale,
        acacia_transform_animation_target2d_get_bone_index,
        acacia_transform_animation_target2d_set_bone_index,
        acacia_transform_animation_target2d_get_import_scale,
        acacia_transform_animation_target2d_set_import_scale,
        acacia_skeleton_collider_get_source,
        acacia_skeleton_collider_set_source,
        acacia_skeleton_collider_get_slot_name,
        acacia_skeleton_collider_set_slot_name,
        acacia_skeleton_collider_get_attachment_override,
        acacia_skeleton_collider_set_attachment_override,
        acacia_skeleton_collider_get_is_trigger,
        acacia_skeleton_collider_set_is_trigger,
        acacia_ragdoll_mapping2d_get_mode,
        acacia_ragdoll_mapping2d_set_mode,
        acacia_ragdoll_mapping2d_get_blend_duration,
        acacia_ragdoll_mapping2d_set_blend_duration,
        acacia_ragdoll_mapping2d_get_recovery_root_bone,
        acacia_ragdoll_mapping2d_set_recovery_root_bone,
        acacia_ragdoll_mapping2d_get_phase,
        acacia_ragdoll_mapping2d_get_blend_weight,
        acacia_ragdoll_mapping2d_bone_count,
        acacia_ragdoll_mapping2d_get_bone,
        acacia_ragdoll_mapping2d_clear_bones,
        acacia_ragdoll_mapping2d_push_bone,
    ],
}

#[cfg(test)]
#[path = "tests/catalog.rs"]
mod catalog_tests;
