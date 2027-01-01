use acacia_animation3d::components::Animator3D;
use acacia_animation3d::engine;
use acacia_core::__private::playback::handle_from_raw;
use acacia_core::Entity;
use acacia_core::playback::PlaybackOwner;
use acacia_ffi_abi::{In, Out, required, utf8};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::ffi::access::{dispatch_component_command, query_owned_playback};
use acacia_scripting_core::script_commands::is_deferred;
use acacia_scripting_core::{FfiEntity, FfiPlaybackHandle, FfiPlaybackStatus, FfiVec3, StatusCode, report};
use acacia_value::Value;

use crate::commands::AnimationCommand;
use acacia_scripting_ffi::domain_commands::push_domain_command;

/// End a playback: its result reads `Cancelled` from now on. `stop` 0 fades it
/// out by its own blend, 1 removes its pose at once; 1 also ends a fade that is
/// already running. A playback that has already ended keeps its result.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator3d_stop_playback(
    entity: FfiEntity,
    handle: FfiPlaybackHandle,
    stop: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let Some(stop) = acacia_core::engine::playback_stop_from_raw(stop) else {
            set_last_error("unknown playback stop mode");
            return StatusCode::InvalidArgument;
        };
        let handle = handle_from_raw(handle.id);
        dispatch_component_command(
            entity,
            |entity| {
                push_domain_command(AnimationCommand::StopPlayback { entity, handle, stop });
            },
            |animator: &mut Animator3D| animator.stop_playback(handle, stop),
        )
    })
}

/// Read a playback's result and remaining pose contribution. A target that is
/// gone reads `TargetLost`, and a handle with nothing behind it reads `Unknown`;
/// neither is an error, so a waiter never has to tell them apart by status.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator3d_query_playback(
    entity: FfiEntity,
    handle: FfiPlaybackHandle,
    out: Out<'_, FfiPlaybackStatus>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| query_owned_playback::<Animator3D>(entity, handle, out, Animator3D::query_playback))
}

/// Give up a handle. Its result is reclaimed and reads `Unknown`; a playback
/// still running keeps playing.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator3d_release_playback(entity: FfiEntity, handle: FfiPlaybackHandle) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let handle = handle_from_raw(handle.id);
        dispatch_component_command(
            entity,
            |entity| {
                push_domain_command(AnimationCommand::ReleasePlayback { entity, handle });
            },
            |animator: &mut Animator3D| animator.release_playback(handle),
        )
    })
}

/// An owner has exited: stop its active playbacks the way each was started,
/// reclaim its results and withdraw its parameter overrides.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator3d_release_playback_owner(entity: FfiEntity, owner: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let owner = acacia_core::engine::playback_owner_from_raw(owner);
        dispatch_component_command(
            entity,
            |entity| {
                push_domain_command(AnimationCommand::ReleasePlaybackOwner { entity, owner });
            },
            |animator: &mut Animator3D| animator.release_owner(owner),
        )
    })
}

fn set_owned(entity: FfiEntity, owner: u64, name: &str, value: Value) -> StatusCode {
    let owner = acacia_core::engine::playback_owner_from_raw(owner);
    if owner == PlaybackOwner::NONE {
        set_last_error("a parameter override needs an owner");
        return StatusCode::InvalidArgument;
    }
    if is_deferred() {
        push_domain_command(AnimationCommand::SetOwnedParameter {
            entity: Entity::from(entity),
            owner,
            name: name.to_string(),
            value,
        });
        return StatusCode::Ok;
    }
    with_animator_mut!(entity, |animator| {
        if engine::animator_set_owned_parameter(&mut animator, owner, name, value) {
            StatusCode::Ok
        } else {
            set_last_error("unknown parameter, wrong kind, non-finite value or too many overrides");
            StatusCode::InvalidArgument
        }
    })
}

/// Override a float parameter until `owner` is released.
///
/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_set_owned_float(
    entity: FfiEntity,
    owner: u64,
    name_ptr: *const u8,
    name_len: i32,
    value: f32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        set_owned(entity, owner, name, Value::from_f32(value))
    })
}

/// Override a bool parameter until `owner` is released.
///
/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_set_owned_bool(
    entity: FfiEntity,
    owner: u64,
    name_ptr: *const u8,
    name_len: i32,
    value: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        set_owned(entity, owner, name, Value::Bool(value != 0))
    })
}

/// Override an int parameter until `owner` is released.
///
/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_set_owned_int(
    entity: FfiEntity,
    owner: u64,
    name_ptr: *const u8,
    name_len: i32,
    value: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        set_owned(entity, owner, name, Value::Int(i64::from(value)))
    })
}

/// Override a vec3 parameter until `owner` is released.
///
/// # Safety
///
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator3d_set_owned_vec3(
    entity: FfiEntity,
    owner: u64,
    name_ptr: *const u8,
    name_len: i32,
    value: In<'_, FfiVec3>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
        let name = match unsafe { utf8(name_ptr, name_len) } {
            Ok(name) => name,
            Err(err) => return report("name_ptr", err),
        };
        let value = match required(value) {
            Ok(value) => value,
            Err(err) => return report("value", err),
        };
        let value = Value::Vec3(acacia_core::Vector3::new(value.x, value.y, value.z));
        set_owned(entity, owner, name, value)
    })
}

#[cfg(test)]
#[path = "tests/playback.rs"]
mod tests;
