use acacia_animation2d::{Animator2D, SpritePlayOptions, SpriteReplacement};
use acacia_core::playback::{PlaybackHandle, PlaybackOwner, PlaybackStatus};
use acacia_core::{AssetId, Entity};
use acacia_ecs::World;
use acacia_scripting_core::abi::{ArgError, IdIn, Out, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands::is_deferred;
use acacia_scripting_core::{FfiEntity, FfiPlaybackHandle, FfiPlaybackStatus, StatusCode, report};

use super::playback::clip_handle;
use crate::commands::Animation2dCommand;
use acacia_scripting_ffi::domain_commands::push_domain_command;

fn no_world() -> StatusCode {
    set_last_error("no world pointer set");
    StatusCode::InternalError
}

fn invalid_argument(message: &str) -> StatusCode {
    set_last_error(message);
    StatusCode::InvalidArgument
}

fn issue_playback(world: &World, entity: Entity) -> Result<PlaybackHandle, StatusCode> {
    if !world.is_alive(entity) {
        set_last_error("entity is not alive");
        return Err(StatusCode::EntityDead);
    }
    let Some(animator) = world.get_component::<Animator2D>(entity) else {
        set_last_error("entity has no Animator2D");
        return Err(StatusCode::ComponentNotFound);
    };
    Ok(animator.issue_playback())
}

pub(crate) fn write_play_owned(
    world: &mut World,
    entity: Entity,
    handle: PlaybackHandle,
    animation: AssetId,
    options: SpritePlayOptions,
) {
    let clip = clip_handle(world, animation);
    if let Some(animator) = world.get_component_mut::<Animator2D>(entity) {
        animator.play_owned_as(handle, clip, options);
    }
}

/// Stopping or releasing on a target that is gone has nothing left to do and
/// succeeds, as the deferred form of the same call does.
fn with_animator_if_present(entity: FfiEntity, f: impl FnOnce(&mut Animator2D)) -> StatusCode {
    let applied = with_world_mut(|world| {
        let entity = Entity::from(entity);
        if world.is_alive(entity)
            && let Some(animator) = world.get_component_mut::<Animator2D>(entity)
        {
            f(animator);
        }
    });
    applied.map_or_else(no_world, |()| StatusCode::Ok)
}

/// Play a `SpriteAnimationClip` from time 0 and write the handle its result is
/// read by. The handle is valid at once, for a deferred call too, which is why
/// the entity must already have an `Animator2D`: unlike
/// [`acacia_animator2d_play`](super::acacia_animator2d_play), this entry point
/// has no animator to issue from otherwise. `replacement` 0 interrupts what is
/// running, 1 refuses the request while anything runs; the refused request
/// still gets a handle, whose result reads `Rejected`. `asset_id_ptr` holds
/// the UUID bytes in RFC 4122 byte order.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_play_owned(
    entity: FfiEntity,
    asset_id_ptr: IdIn<'_>,
    speed: f32,
    owner: u64,
    replacement: u8,
    out: Out<'_, FfiPlaybackHandle>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    if !speed.is_finite() {
        return invalid_argument("sprite animation speed must be finite");
    }
    let Some(replacement) = SpriteReplacement::from_raw(replacement) else {
        return invalid_argument("unknown sprite replacement policy");
    };
    let animation = match required(asset_id_ptr) {
        Ok(bytes) => AssetId::from_uuid(uuid::Uuid::from_bytes(*bytes)),
        Err(err) => return report("asset_id_ptr", err),
    };
    let options = SpritePlayOptions {
        speed,
        owner: PlaybackOwner::from_raw(owner),
        replacement,
    };
    let entity = Entity::from(entity);

    if is_deferred() {
        return read_world(|world| {
            let handle = match issue_playback(world, entity) {
                Ok(handle) => handle,
                Err(status) => return status,
            };
            out.write(FfiPlaybackHandle { id: handle.id() });
            push_domain_command(Animation2dCommand::PlayOwned {
                entity,
                handle,
                animation,
                options,
            });
            StatusCode::Ok
        })
        .unwrap_or_else(no_world);
    }

    with_world_mut(|world| {
        let handle = match issue_playback(world, entity) {
            Ok(handle) => handle,
            Err(status) => return status,
        };
        write_play_owned(world, entity, handle, animation, options);
        out.write(FfiPlaybackHandle { id: handle.id() });
        StatusCode::Ok
    })
    .unwrap_or_else(no_world)
}

/// End a playback: its result reads `Cancelled` from now on and the animator
/// holds the frame it reached. A playback that has already ended keeps its
/// result. A sprite has nothing to fade, so there is no stop mode to choose.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_stop_playback(
    entity: FfiEntity,
    handle: FfiPlaybackHandle,
) -> StatusCode {
    let handle = PlaybackHandle::from_raw(handle.id);
    if is_deferred() {
        push_domain_command(Animation2dCommand::StopPlayback {
            entity: Entity::from(entity),
            handle,
        });
        return StatusCode::Ok;
    }
    with_animator_if_present(entity, |animator| animator.stop_playback(handle))
}

/// Read a playback's result and remaining contribution. A target that is gone
/// reads `TargetLost`, and a handle with nothing behind it reads `Unknown`;
/// neither is an error, so a waiter never has to tell them apart by status.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_query_playback(
    entity: FfiEntity,
    handle: FfiPlaybackHandle,
    out: Out<'_, FfiPlaybackStatus>,
) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    let handle = PlaybackHandle::from_raw(handle.id);
    let status = read_world(|world| {
        let entity = Entity::from(entity);
        if !handle.is_valid() {
            PlaybackStatus::UNKNOWN
        } else if !world.is_alive(entity) {
            PlaybackStatus::TARGET_LOST
        } else {
            world
                .get_component::<Animator2D>(entity)
                .map_or(PlaybackStatus::TARGET_LOST, |animator| {
                    animator.playback_status(handle)
                })
        }
    });
    let Some(status) = status else {
        return no_world();
    };
    out.write(FfiPlaybackStatus {
        result: status.result as u8,
        contribution: status.contribution as u8,
    });
    StatusCode::Ok
}

/// Give up a handle. Its result is reclaimed and reads `Unknown`; a playback
/// still running keeps playing.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_release_playback(
    entity: FfiEntity,
    handle: FfiPlaybackHandle,
) -> StatusCode {
    let handle = PlaybackHandle::from_raw(handle.id);
    if is_deferred() {
        push_domain_command(Animation2dCommand::ReleasePlayback {
            entity: Entity::from(entity),
            handle,
        });
        return StatusCode::Ok;
    }
    with_animator_if_present(entity, |animator| animator.release_playback(handle))
}

/// An owner has exited: stop what it still plays and reclaim its results.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_release_playback_owner(
    entity: FfiEntity,
    owner: u64,
) -> StatusCode {
    let owner = PlaybackOwner::from_raw(owner);
    if is_deferred() {
        push_domain_command(Animation2dCommand::ReleaseOwner {
            entity: Entity::from(entity),
            owner,
        });
        return StatusCode::Ok;
    }
    with_animator_if_present(entity, |animator| animator.release_owner(owner))
}
