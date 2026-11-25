use acacia_animation3d::components::{Animator3D, ParameterValue};
use acacia_core::Entity;
use acacia_core::playback::{PlaybackHandle, PlaybackOwner, PlaybackStatus, PlaybackStop};
use acacia_scripting_core::abi::{ArgError, In, Out, required, utf8};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands::is_deferred;
use acacia_scripting_core::{
    FfiEntity, FfiPlaybackHandle, FfiPlaybackStatus, FfiVec3, StatusCode, report,
};

use crate::commands::AnimationCommand;
use acacia_scripting_ffi::domain_commands::push_domain_command;

/// Stopping or releasing on a target that is gone has nothing left to do and
/// succeeds, as the deferred form of the same call does.
fn with_animator_if_present(entity: FfiEntity, f: impl FnOnce(&mut Animator3D)) -> StatusCode {
    let applied = with_world_mut(|world| {
        let entity = Entity::from(entity);
        if world.is_alive(entity)
            && let Some(animator) = world.get_component_mut::<Animator3D>(entity)
        {
            f(animator);
        }
    });
    match applied {
        Some(()) => StatusCode::Ok,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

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
    let Some(stop) = PlaybackStop::from_raw(stop) else {
        set_last_error("unknown playback stop mode");
        return StatusCode::InvalidArgument;
    };
    let handle = PlaybackHandle::from_raw(handle.id);
    if is_deferred() {
        push_domain_command(AnimationCommand::StopPlayback {
            entity: Entity::from(entity),
            handle,
            stop,
        });
        return StatusCode::Ok;
    }
    with_animator_if_present(entity, |animator| animator.stop_playback(handle, stop))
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
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    let handle = PlaybackHandle::from_raw(handle.id);
    let state = read_world(|world| {
        let entity = Entity::from(entity);
        if !handle.is_valid() {
            PlaybackStatus::UNKNOWN
        } else if !world.is_alive(entity) {
            PlaybackStatus::TARGET_LOST
        } else {
            world
                .get_component::<Animator3D>(entity)
                .map_or(PlaybackStatus::TARGET_LOST, |animator| {
                    animator.playback_status(handle)
                })
        }
    });
    let Some(state) = state else {
        set_last_error("no world pointer set");
        return StatusCode::InternalError;
    };
    out.write(FfiPlaybackStatus {
        result: state.result as u8,
        contribution: state.contribution as u8,
    });
    StatusCode::Ok
}

/// Give up a handle. Its result is reclaimed and reads `Unknown`; a playback
/// still running keeps playing.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator3d_release_playback(
    entity: FfiEntity,
    handle: FfiPlaybackHandle,
) -> StatusCode {
    let handle = PlaybackHandle::from_raw(handle.id);
    if is_deferred() {
        push_domain_command(AnimationCommand::ReleasePlayback {
            entity: Entity::from(entity),
            handle,
        });
        return StatusCode::Ok;
    }
    with_animator_if_present(entity, |animator| animator.release_playback(handle))
}

/// An owner has exited: stop its active playbacks the way each was started,
/// reclaim its results and withdraw its parameter overrides.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator3d_release_playback_owner(
    entity: FfiEntity,
    owner: u64,
) -> StatusCode {
    let owner = PlaybackOwner::from_raw(owner);
    if is_deferred() {
        push_domain_command(AnimationCommand::ReleasePlaybackOwner {
            entity: Entity::from(entity),
            owner,
        });
        return StatusCode::Ok;
    }
    with_animator_if_present(entity, |animator| animator.release_owner(owner))
}

fn set_owned(entity: FfiEntity, owner: u64, name: &str, value: ParameterValue) -> StatusCode {
    let owner = PlaybackOwner::from_raw(owner);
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
        if animator.set_owned_parameter(owner, name, value) {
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
    // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
    let name = match unsafe { utf8(name_ptr, name_len) } {
        Ok(name) => name,
        Err(err) => return report("name_ptr", err),
    };
    set_owned(entity, owner, name, ParameterValue::Float(value))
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
    // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
    let name = match unsafe { utf8(name_ptr, name_len) } {
        Ok(name) => name,
        Err(err) => return report("name_ptr", err),
    };
    set_owned(entity, owner, name, ParameterValue::Bool(value != 0))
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
    // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
    let name = match unsafe { utf8(name_ptr, name_len) } {
        Ok(name) => name,
        Err(err) => return report("name_ptr", err),
    };
    set_owned(entity, owner, name, ParameterValue::Int(value))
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
    // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
    let name = match unsafe { utf8(name_ptr, name_len) } {
        Ok(name) => name,
        Err(err) => return report("name_ptr", err),
    };
    let value = match required(value) {
        Ok(value) => value,
        Err(err) => return report("value", err),
    };
    let value = ParameterValue::Vec3(glam::Vec3::new(value.x, value.y, value.z));
    set_owned(entity, owner, name, value)
}

#[cfg(test)]
#[path = "tests/playback.rs"]
mod tests;
