use super::{FfiEntity, StatusCode, set_last_error, with_world_mut};
use crate::commands::AnimationCommand;
use acacia_animation3d::{AnimationLodMode, Animator3D};
use acacia_core::Entity;
use acacia_scripting_ffi::domain_commands::push_domain_command;

/// Sets the level and takes it from the view, so the next frame keeps it.
pub(crate) fn pin_lod_level(animator: &mut Animator3D, level: u8) {
    animator.lod_mode = AnimationLodMode::Manual;
    animator.lod_level = level;
}

/// Read who sets the animator's bone LOD level (0 = view, 1 = manual).
///
/// # Safety
/// `out` must be writable and a valid world context must be set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_get_lod_mode(entity: FfiEntity, out: *mut u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            set_last_error("null output pointer");
            return StatusCode::InvalidArgument;
        }
        with_animator!(entity, |animator| {
            // SAFETY: `out` was checked non-null and C# passes it as one writable byte.
            unsafe {
                *out = match animator.lod_mode {
                    AnimationLodMode::View => 0,
                    AnimationLodMode::Manual => 1,
                }
            };
            StatusCode::Ok
        })
    })
}

/// Select who sets the animator's bone LOD level (0 = view, 1 = manual).
///
/// # Safety
/// Caller must ensure a valid world context is set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_set_lod_mode(entity: FfiEntity, mode: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let mode = match mode {
            0 => AnimationLodMode::View,
            1 => AnimationLodMode::Manual,
            _ => {
                set_last_error("animation LOD mode must be view (0) or manual (1)");
                return StatusCode::InvalidArgument;
            }
        };
        if acacia_scripting_core::script_commands::is_deferred() {
            return with_animator!(entity, |_animator| {
                push_domain_command(AnimationCommand::SetAnimator3DLodMode {
                    entity: Entity::from(entity),
                    mode,
                });
                StatusCode::Ok
            });
        }
        with_animator_mut!(entity, |animator| {
            animator.lod_mode = mode;
            StatusCode::Ok
        })
    })
}

/// Read the animator's bone LOD level (0 = full detail).
///
/// # Safety
/// `out` must be writable and a valid world context must be set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_get_lod_level(entity: FfiEntity, out: *mut u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out.is_null() {
            set_last_error("null output pointer");
            return StatusCode::InvalidArgument;
        }
        with_animator!(entity, |animator| {
            // SAFETY: `out` was checked non-null and C# passes it as one writable byte.
            unsafe { *out = animator.lod_level };
            StatusCode::Ok
        })
    })
}

/// Set the animator's bone LOD level and switch it to manual LOD mode.
///
/// # Safety
/// Caller must ensure a valid world context is set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_set_lod_level(entity: FfiEntity, level: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if acacia_scripting_core::script_commands::is_deferred() {
            return with_animator!(entity, |_animator| {
                push_domain_command(AnimationCommand::SetAnimator3DLodLevel {
                    entity: Entity::from(entity),
                    level,
                });
                StatusCode::Ok
            });
        }
        with_animator_mut!(entity, |animator| {
            pin_lod_level(animator, level);
            StatusCode::Ok
        })
    })
}

#[cfg(test)]
#[path = "tests/lod.rs"]
mod tests;
