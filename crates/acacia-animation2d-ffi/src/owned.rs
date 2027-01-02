use acacia_animation2d::{SpriteAnimator, SpritePlayOptions, engine};
use acacia_core::__private::playback::{handle_from_raw, handle_value};
use acacia_core::playback::PlaybackHandle;
use acacia_core::{AssetId, Entity};
use acacia_ecs::World;
use acacia_ffi_abi::{ArgError, IdIn, Out, required};
use acacia_loader::AssetServer;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{
    dispatch_component_command, no_world_status, query_owned_playback, read_world, write_world as with_world_mut,
};
use acacia_scripting_core::script_commands::is_deferred;
use acacia_scripting_core::{FfiEntity, FfiPlaybackHandle, FfiPlaybackStatus, StatusCode, report};

use crate::commands::Animation2dCommand;
use crate::refusal::refuse_sprite;
use acacia_scripting_ffi::domain_commands::push_domain_command;

fn invalid_argument(message: &str) -> StatusCode {
    set_last_error(message);
    StatusCode::InvalidArgument
}

fn issue_playback(world: &World, entity: Entity) -> Result<PlaybackHandle, StatusCode> {
    if !world.is_alive(entity) {
        set_last_error("entity is not alive");
        return Err(StatusCode::EntityDead);
    }
    let Some(animator) = world.get_component::<SpriteAnimator>(entity) else {
        set_last_error("entity has no SpriteAnimator");
        return Err(StatusCode::ComponentNotFound);
    };
    Ok(engine::animator_issue_playback(&animator))
}

pub(crate) fn write_play_owned(
    world: &mut World,
    entity: Entity,
    handle: PlaybackHandle,
    animation: AssetId,
    options: SpritePlayOptions,
) {
    let clip = engine::clip_handle(world.get_resource::<AssetServer>().as_deref(), animation);
    if let Some(mut animator) = world.get_component_mut::<SpriteAnimator>(entity) {
        engine::animator_play_owned_as(&mut animator, handle, clip, options);
    }
}

/// Play a `SpriteAnimationClip` from time 0 and write the handle its result is
/// read by. The handle is valid at once, for a deferred call too, which is why
/// the entity must already have a `SpriteAnimator`: unlike
/// [`acacia_sprite_animator_play`](super::acacia_sprite_animator_play), this entry point
/// has no animator to issue from otherwise. `replacement` 0 interrupts what is
/// running, 1 refuses the request while anything runs; the refused request
/// still gets a handle, whose result reads `Rejected`. `asset_id_ptr` holds
/// the UUID bytes in RFC 4122 byte order.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_animator_play_owned(
    entity: FfiEntity,
    asset_id_ptr: IdIn<'_>,
    speed: f32,
    owner: u64,
    replacement: u8,
    out: Out<'_, FfiPlaybackHandle>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        if let Err(error) = engine::check_speed(speed) {
            return refuse_sprite(&error);
        }
        let Some(replacement) = engine::sprite_replacement_from_raw(replacement) else {
            return invalid_argument("unknown sprite replacement policy");
        };
        let animation = match required(asset_id_ptr) {
            Ok(bytes) => AssetId::from_uuid(uuid::Uuid::from_bytes(*bytes)),
            Err(err) => return report("asset_id_ptr", err),
        };
        let options = SpritePlayOptions::default()
            .with_speed(speed)
            .with_owner(acacia_core::engine::playback_owner_from_raw(owner))
            .with_replacement(replacement);
        let entity = Entity::from(entity);

        if is_deferred() {
            return read_world(|world| {
                let handle = match issue_playback(world, entity) {
                    Ok(handle) => handle,
                    Err(status) => return status,
                };
                out.write(FfiPlaybackHandle {
                    id: handle_value(handle),
                });
                push_domain_command(Animation2dCommand::PlayOwned {
                    entity,
                    handle,
                    animation,
                    options,
                });
                StatusCode::Ok
            })
            .unwrap_or_else(no_world_status);
        }

        with_world_mut(|world| {
            let handle = match issue_playback(world, entity) {
                Ok(handle) => handle,
                Err(status) => return status,
            };
            write_play_owned(world, entity, handle, animation, options);
            out.write(FfiPlaybackHandle {
                id: handle_value(handle),
            });
            StatusCode::Ok
        })
        .unwrap_or_else(no_world_status)
    })
}

/// End a playback: its result reads `Cancelled` from now on and the animator
/// holds the frame it reached. A playback that has already ended keeps its
/// result. A sprite has nothing to fade, so there is no stop mode to choose.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_animator_stop_playback(entity: FfiEntity, handle: FfiPlaybackHandle) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let handle = handle_from_raw(handle.id);
        dispatch_component_command(
            entity,
            |entity| {
                push_domain_command(Animation2dCommand::StopPlayback { entity, handle });
            },
            |animator: &mut SpriteAnimator| animator.stop_playback(handle),
        )
    })
}

/// Read a playback's result and remaining contribution. A target that is gone
/// reads `TargetLost`, and a handle with nothing behind it reads `Unknown`;
/// neither is an error, so a waiter never has to tell them apart by status.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_animator_query_playback(
    entity: FfiEntity,
    handle: FfiPlaybackHandle,
    out: Out<'_, FfiPlaybackStatus>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        query_owned_playback::<SpriteAnimator>(entity, handle, out, SpriteAnimator::query_playback)
    })
}

/// Give up a handle. Its result is reclaimed and reads `Unknown`; a playback
/// still running keeps playing.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_animator_release_playback(entity: FfiEntity, handle: FfiPlaybackHandle) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let handle = handle_from_raw(handle.id);
        dispatch_component_command(
            entity,
            |entity| {
                push_domain_command(Animation2dCommand::ReleasePlayback { entity, handle });
            },
            |animator: &mut SpriteAnimator| animator.release_playback(handle),
        )
    })
}

/// An owner has exited: stop what it still plays and reclaim its results.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_animator_release_playback_owner(entity: FfiEntity, owner: u64) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let owner = acacia_core::engine::playback_owner_from_raw(owner);
        dispatch_component_command(
            entity,
            |entity| {
                push_domain_command(Animation2dCommand::ReleaseOwner { entity, owner });
            },
            |animator: &mut SpriteAnimator| animator.release_owner(owner),
        )
    })
}
