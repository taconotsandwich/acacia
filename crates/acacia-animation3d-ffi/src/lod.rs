use super::{ANIMATOR3D_OVERLAY, FfiEntity, MISSING_ANIMATOR3D, StatusCode, set_last_error};
use acacia_animation_core::AnimationLodMode;
use acacia_animation3d::{Animator3D, engine};
use acacia_core::Entity;
use acacia_ffi_abi::Out;
use acacia_scripting_core::checked_write::{read_component_with, write_component};

/// Read who sets the animator's bone LOD level (0 = view, 1 = manual).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator3d_get_lod_mode(entity: FfiEntity, out: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            set_last_error("null output pointer");
            return StatusCode::InvalidArgument;
        }
        read_component_with(
            Entity::from(entity),
            ANIMATOR3D_OVERLAY,
            MISSING_ANIMATOR3D,
            |animator: &Animator3D| {
                out.write(match animator.lod_mode() {
                    AnimationLodMode::View => 0,
                    AnimationLodMode::Manual => 1,
                });
                StatusCode::Ok
            },
        )
        .unwrap_or_else(|status| status)
    })
}

/// Select who sets the animator's bone LOD level (0 = view, 1 = manual).
///
/// # Safety
/// Caller must ensure a valid world context is set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_set_lod_mode(entity: FfiEntity, mode: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let mode = match mode {
            0 => AnimationLodMode::View,
            1 => AnimationLodMode::Manual,
            _ => {
                set_last_error("animation LOD mode must be view (0) or manual (1)");
                return StatusCode::InvalidArgument;
            }
        };
        write_component::<Animator3D, AnimationLodMode, &'static str>(
            Entity::from(entity),
            ANIMATOR3D_OVERLAY,
            MISSING_ANIMATOR3D,
            |_| Ok(mode),
            engine::apply_lod_mode,
        )
    })
}

/// Read the animator's bone LOD level (0 = full detail).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator3d_get_lod_level(entity: FfiEntity, out: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            set_last_error("null output pointer");
            return StatusCode::InvalidArgument;
        }
        read_component_with(
            Entity::from(entity),
            ANIMATOR3D_OVERLAY,
            MISSING_ANIMATOR3D,
            |animator: &Animator3D| {
                out.write(animator.lod_level());
                StatusCode::Ok
            },
        )
        .unwrap_or_else(|status| status)
    })
}

/// Set the animator's bone LOD level and switch it to manual LOD mode.
///
/// # Safety
/// Caller must ensure a valid world context is set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_set_lod_level(entity: FfiEntity, level: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component::<Animator3D, u8, &'static str>(
            Entity::from(entity),
            ANIMATOR3D_OVERLAY,
            MISSING_ANIMATOR3D,
            |_| Ok(level),
            engine::apply_lod_level,
        )
    })
}

#[cfg(test)]
#[path = "tests/lod.rs"]
mod tests;
