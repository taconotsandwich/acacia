use crate::ffi_types::FfiRootMotionDelta;
use crate::ffi_types::FfiRootMotionMode;
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::abi::{ArgError, Out, utf8};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::ffi::clock::{parse_clock_id, write_clock_name};
use acacia_scripting_core::{StatusCode, report};

// ---------------------------------------------------------------------------
// Helper: get Animator3D component (read-only)
// ---------------------------------------------------------------------------

macro_rules! with_animator {
    ($entity:expr, |$animator:ident| $body:expr) => {
        acacia_scripting_core::ffi::access::read_component_or_report::<acacia_animation3d::components::Animator3D, _>(
            acacia_core::Entity::from($entity),
            "entity has no Animator3D",
            |$animator| $body,
        )
        .unwrap_or_else(|status| status)
    };
}

macro_rules! with_animator_mut {
    ($entity:expr, |$animator:ident| $body:expr) => {
        match with_world_mut(|world| {
            let e = acacia_core::Entity::from($entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            match world.get_component_mut::<acacia_animation3d::components::Animator3D>(e) {
                Some($animator) => $body,
                None => {
                    set_last_error("entity has no Animator3D");
                    StatusCode::ComponentNotFound
                }
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    };
}

pub(crate) mod checkpoints;
mod parameters;
pub use checkpoints::{
    acacia_animation_checkpoint_release, acacia_animation_checkpoint_restore, acacia_animation_checkpoint_status,
    acacia_animator3d_capture_checkpoint,
};
pub(crate) mod runtime;
pub use parameters::{
    acacia_animator3d_get_bool, acacia_animator3d_get_float, acacia_animator3d_get_int, acacia_animator3d_get_vec3,
    acacia_animator3d_parameter_kind, acacia_animator3d_set_bool, acacia_animator3d_set_float,
    acacia_animator3d_set_int, acacia_animator3d_set_trigger, acacia_animator3d_set_vec3,
};
pub use runtime::{
    acacia_animation_get_cadence, acacia_animation_get_streaming_budget, acacia_animation_set_cadence,
    acacia_animation_set_streaming_budget, acacia_animation_streaming_stats, acacia_animator3d_configure_diagnostics,
    acacia_animator3d_diagnostics,
};

mod graph;
pub(crate) use graph::write_graph;
pub use graph::{acacia_animator3d_graph, acacia_animator3d_set_graph};
pub(crate) mod ragdoll;
pub use ragdoll::{
    acacia_animator3d_configure_ragdoll, acacia_animator3d_ragdoll_state, acacia_animator3d_ragdoll_transition,
};
pub(crate) mod lod;
pub use lod::{
    acacia_animator3d_get_lod_level, acacia_animator3d_get_lod_mode, acacia_animator3d_set_lod_level,
    acacia_animator3d_set_lod_mode,
};

// ===========================================================================
// Animator3D properties
// ===========================================================================

/// Get the playback speed multiplier of the Animator3D.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator3d_get_speed(entity: FfiEntity, out: Out<'_, f32>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        with_animator!(entity, |animator| {
            out.write(animator.speed);
            StatusCode::Ok
        })
    })
}

/// Set the playback speed multiplier of the Animator3D.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator3d_set_speed(entity: FfiEntity, speed: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if acacia_scripting_core::script_commands::is_deferred() {
            acacia_scripting_ffi::domain_commands::push_domain_command(
                crate::commands::AnimationCommand::SetAnimator3DSpeed {
                    entity: acacia_core::Entity::from(entity),
                    speed,
                },
            );
            return StatusCode::Ok;
        }

        with_animator_mut!(entity, |animator| {
            animator.speed = speed;
            StatusCode::Ok
        })
    })
}

/// Read the animator's simulation clock.
///
/// # Safety
/// `out` must be writable and a valid world context must be set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_get_update_mode(entity: FfiEntity, out: *mut u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            set_last_error("null output pointer");
            return StatusCode::InvalidArgument;
        }
        with_animator!(entity, |animator| {
            // SAFETY: `out` was checked non-null and C# passes it as one writable byte.
            unsafe {
                *out = match animator.update_mode {
                    acacia_animation3d::AnimationUpdateMode::Frame => 0,
                    acacia_animation3d::AnimationUpdateMode::Fixed => 1,
                }
            };
            StatusCode::Ok
        })
    })
}

/// Select the animator's simulation clock.
///
/// # Safety
/// Caller must ensure a valid world context is set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_set_update_mode(entity: FfiEntity, mode: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let mode = match mode {
            0 => acacia_animation3d::AnimationUpdateMode::Frame,
            1 => acacia_animation3d::AnimationUpdateMode::Fixed,
            _ => {
                set_last_error("animation update mode must be frame (0) or fixed (1)");
                return StatusCode::InvalidArgument;
            }
        };
        if acacia_scripting_core::script_commands::is_deferred() {
            return with_animator!(entity, |_animator| {
                acacia_scripting_ffi::domain_commands::push_domain_command(
                    crate::commands::AnimationCommand::SetAnimator3DUpdateMode {
                        entity: acacia_core::Entity::from(entity),
                        mode,
                    },
                );
                StatusCode::Ok
            });
        }
        with_animator_mut!(entity, |animator| {
            animator.update_mode = mode;
            StatusCode::Ok
        })
    })
}

/// Read the clock domain name driving this animator.
///
/// # Safety
/// `out_ptr` must point to `out_cap` writable bytes when non-empty, and `out_len` must be valid.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_get_clock(
    entity: FfiEntity,
    out_ptr: *mut u8,
    out_cap: i32,
    out_len: Out<'_, u32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_len.is_null() {
            return report("out_len", ArgError::Null { len: None });
        }
        with_animator!(entity, |animator| {
            // SAFETY: Caller guarantees `out_ptr` points to `out_cap` writable bytes.
            unsafe { write_clock_name(Some(animator.clock), out_ptr, out_cap, out_len) }
        })
    })
}

/// Assign the clock domain driving this animator.
///
/// # Safety
/// `name_ptr` must point to `name_len` readable UTF-8 bytes when `name_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_set_clock(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: Caller upholds `name_ptr` pointing to `name_len` readable bytes.
        let clock = match unsafe { parse_clock_id(name_ptr, name_len) } {
            Ok(clock) => clock,
            Err(status) => return status,
        };
        if acacia_scripting_core::script_commands::is_deferred() {
            return with_animator!(entity, |_animator| {
                acacia_scripting_ffi::domain_commands::push_domain_command(
                    crate::commands::AnimationCommand::SetAnimator3DClock {
                        entity: acacia_core::Entity::from(entity),
                        clock,
                    },
                );
                StatusCode::Ok
            });
        }
        with_animator_mut!(entity, |animator| {
            animator.clock = clock;
            StatusCode::Ok
        })
    })
}
/// Get the root motion mode as a RootMotionMode enum value.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator3d_get_root_motion_mode(entity: FfiEntity, out: Out<'_, u8>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        with_animator!(entity, |animator| {
            out.write(crate::conversions::root_motion_mode_to_ffi(animator.root_motion_mode).0);
            StatusCode::Ok
        })
    })
}

/// Set the root motion mode from a RootMotionMode enum value.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator3d_set_root_motion_mode(entity: FfiEntity, mode: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let rm_mode = crate::conversions::root_motion_mode_from_ffi(FfiRootMotionMode(mode));

        if acacia_scripting_core::script_commands::is_deferred() {
            acacia_scripting_ffi::domain_commands::push_domain_command(
                crate::commands::AnimationCommand::SetAnimator3DRootMotionMode {
                    entity: acacia_core::Entity::from(entity),
                    mode: rm_mode,
                },
            );
            return StatusCode::Ok;
        }

        with_animator_mut!(entity, |animator| {
            animator.root_motion_mode = rm_mode;
            StatusCode::Ok
        })
    })
}

/// Read the root motion delta (translation + rotation) from the current frame.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator3d_get_root_motion_delta(
    entity: FfiEntity,
    out: Out<'_, FfiRootMotionDelta>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }

        match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            match world.get_component::<acacia_animation3d::root_motion::RootMotionDelta>(e) {
                Some(delta) => {
                    out.write(crate::conversions::root_motion_delta_to_ffi(*delta));
                    StatusCode::Ok
                }
                None => {
                    // No RootMotionDelta component — write zero delta.
                    out.write(FfiRootMotionDelta {
                        translation: glam::Vec3::ZERO,
                        rotation: glam::Quat::IDENTITY.into(),
                    });
                    StatusCode::Ok
                }
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

// ===========================================================================
// Tag queries
// ===========================================================================

/// Check if a named animation tag is currently active.
///
/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0. Writes
/// 0 or 1 to `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_is_tag_active(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out: Out<'_, u8>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }

        with_animator!(entity, |animator| {
            out.write(animator.is_tag_active(name) as u8);
            StatusCode::Ok
        })
    })
}

pub(crate) mod montage;
pub use montage::{
    acacia_animator3d_is_montage_active, acacia_animator3d_montage_jump, acacia_animator3d_play_montage,
    acacia_animator3d_play_montage_authored,
};

mod playback;
pub use playback::{
    acacia_animator3d_query_playback, acacia_animator3d_release_playback, acacia_animator3d_release_playback_owner,
    acacia_animator3d_set_owned_bool, acacia_animator3d_set_owned_float, acacia_animator3d_set_owned_int,
    acacia_animator3d_set_owned_vec3, acacia_animator3d_stop_playback,
};

#[cfg(any(test, feature = "benchmarks"))]
pub mod benchmarks;

mod state_playback;
pub use state_playback::{acacia_animator3d_play_state, acacia_animator3d_seek_state, acacia_animator3d_then_state};

mod skeleton;
pub use skeleton::{acacia_skeleton_bone_count, acacia_skeleton_get_bone_index};

#[cfg(test)]
#[path = "tests/timing.rs"]
mod timing_tests;

#[cfg(test)]
#[path = "tests/root_motion.rs"]
mod root_motion_tests;

pub mod commands;
mod registration;
pub use registration::register;
#[cfg(feature = "test-fixtures")]
mod test_fixtures;
#[cfg(feature = "test-fixtures")]
pub use test_fixtures::{
    acacia_test_animation_begin_script, acacia_test_animation_catalog_unloadable, acacia_test_animation_end_script,
    acacia_test_animation_load_graph, acacia_test_animation_load_montage, acacia_test_animation_load_pose_clip,
    acacia_test_animation_load_sprite_clip, acacia_test_animation_step, acacia_test_animation_world_install,
    acacia_test_animation_world_uninstall, acacia_test_animator3d_attach,
};
#[cfg(feature = "rendering3d")]
pub mod blend_shapes;
pub mod conversions;
#[cfg(feature = "rendering3d")]
use blend_shapes::{
    acacia_skinned_mesh_renderer_clear_blend_shape_weights, acacia_skinned_mesh_renderer_find_blend_shape,
    acacia_skinned_mesh_renderer_get_blend_shape_count, acacia_skinned_mesh_renderer_get_blend_shape_name,
    acacia_skinned_mesh_renderer_get_blend_shape_state, acacia_skinned_mesh_renderer_get_blend_shape_weight,
    acacia_skinned_mesh_renderer_get_blend_shape_weight_index, acacia_skinned_mesh_renderer_get_morph_binding_weight,
    acacia_skinned_mesh_renderer_set_blend_shape_weight, acacia_skinned_mesh_renderer_set_blend_shape_weight_index,
    acacia_skinned_mesh_renderer_set_morph_binding_weight,
};

acacia_scripting_core::domain_ffi_exports! {
    domain: "acacia-animation3d-ffi",
    exports: [
        #[cfg(feature = "rendering3d")]
        acacia_skinned_mesh_renderer_set_morph_binding_weight,
        #[cfg(feature = "rendering3d")]
        acacia_skinned_mesh_renderer_get_morph_binding_weight,
        #[cfg(feature = "rendering3d")]
        acacia_skinned_mesh_renderer_set_blend_shape_weight,
        #[cfg(feature = "rendering3d")]
        acacia_skinned_mesh_renderer_get_blend_shape_weight,
        #[cfg(feature = "rendering3d")]
        acacia_skinned_mesh_renderer_clear_blend_shape_weights,
        #[cfg(feature = "rendering3d")]
        acacia_skinned_mesh_renderer_get_blend_shape_state,
        #[cfg(feature = "rendering3d")]
        acacia_skinned_mesh_renderer_get_blend_shape_count,
        #[cfg(feature = "rendering3d")]
        acacia_skinned_mesh_renderer_get_blend_shape_name,
        #[cfg(feature = "rendering3d")]
        acacia_skinned_mesh_renderer_find_blend_shape,
        #[cfg(feature = "rendering3d")]
        acacia_skinned_mesh_renderer_set_blend_shape_weight_index,
        #[cfg(feature = "rendering3d")]
        acacia_skinned_mesh_renderer_get_blend_shape_weight_index,
        acacia_animator3d_capture_checkpoint,
        acacia_animation_checkpoint_status,
        acacia_animation_checkpoint_restore,
        acacia_animation_checkpoint_release,
        acacia_animator3d_set_graph,
        acacia_animator3d_graph,
        acacia_animator3d_get_speed,
        acacia_animator3d_set_speed,
        acacia_animator3d_get_update_mode,
        acacia_animator3d_set_update_mode,
        acacia_animator3d_get_clock,
        acacia_animator3d_set_clock,
        acacia_animator3d_get_root_motion_mode,
        acacia_animator3d_set_root_motion_mode,
        acacia_animator3d_get_root_motion_delta,
        acacia_animator3d_is_tag_active,
        acacia_animator3d_get_lod_mode,
        acacia_animator3d_set_lod_mode,
        acacia_animator3d_get_lod_level,
        acacia_animator3d_set_lod_level,
        acacia_animator3d_play_montage,
        acacia_animator3d_play_montage_authored,
        acacia_animator3d_is_montage_active,
        acacia_animator3d_montage_jump,
        acacia_animator3d_set_float,
        acacia_animator3d_set_bool,
        acacia_animator3d_set_int,
        acacia_animator3d_set_trigger,
        acacia_animator3d_set_vec3,
        acacia_animator3d_get_float,
        acacia_animator3d_parameter_kind,
        acacia_animator3d_get_bool,
        acacia_animator3d_get_int,
        acacia_animator3d_get_vec3,
        acacia_animator3d_stop_playback,
        acacia_animator3d_query_playback,
        acacia_animator3d_release_playback,
        acacia_animator3d_release_playback_owner,
        acacia_animator3d_set_owned_float,
        acacia_animator3d_set_owned_bool,
        acacia_animator3d_set_owned_int,
        acacia_animator3d_set_owned_vec3,
        acacia_animator3d_configure_ragdoll,
        acacia_animator3d_ragdoll_transition,
        acacia_animator3d_ragdoll_state,
        acacia_animation_get_streaming_budget,
        acacia_animation_set_streaming_budget,
        acacia_animation_streaming_stats,
        acacia_animation_get_cadence,
        acacia_animation_set_cadence,
        acacia_animator3d_configure_diagnostics,
        acacia_animator3d_diagnostics,
        acacia_skeleton_bone_count,
        acacia_skeleton_get_bone_index,
        acacia_animator3d_play_state,
        acacia_animator3d_then_state,
        acacia_animator3d_seek_state,
        #[cfg(feature = "test-fixtures")]
        acacia_test_animation_world_install,
        #[cfg(feature = "test-fixtures")]
        acacia_test_animation_world_uninstall,
        #[cfg(feature = "test-fixtures")]
        acacia_test_animation_step,
        #[cfg(feature = "test-fixtures")]
        acacia_test_animation_begin_script,
        #[cfg(feature = "test-fixtures")]
        acacia_test_animation_end_script,
        #[cfg(feature = "test-fixtures")]
        acacia_test_animation_catalog_unloadable,
        #[cfg(feature = "test-fixtures")]
        acacia_test_animation_load_sprite_clip,
        #[cfg(feature = "test-fixtures")]
        acacia_test_animation_load_pose_clip,
        #[cfg(feature = "test-fixtures")]
        acacia_test_animation_load_montage,
        #[cfg(feature = "test-fixtures")]
        acacia_test_animation_load_graph,
        #[cfg(feature = "test-fixtures")]
        acacia_test_animator3d_attach,
    ],
}

#[cfg(test)]
#[path = "tests/catalog.rs"]
mod catalog_tests;

pub mod ffi_types {
    use acacia_scripting_core::{FfiEntity, FfiQuat};
    use glam::Vec3;

    include!("ffi_types_animation3d.rs");
}
