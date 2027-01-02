use acacia_animation2d::{SpriteAnimationClip, SpriteAnimator, SpritePlayError, engine};
use acacia_core::AssetId;
use acacia_ffi_abi::{IdIn, required};
use acacia_loader::AssetServer;
use acacia_scripting_core::checked_write::{write_component, write_component_with_status};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world as with_world_mut};
use acacia_scripting_core::ffi::clock::parse_clock_id;
use acacia_scripting_core::script_commands::{
    is_deferred, overlay_change_value, overlay_read_value, overlay_record_value, push_world_command,
};
use acacia_scripting_core::{FfiEntity, StatusCode, report};

use crate::refusal::refuse_sprite;
use crate::{MISSING_SPRITE_ANIMATOR, SPRITE_ANIMATOR_OVERLAY};

pub(crate) fn write_play(world: &mut acacia_ecs::World, entity: acacia_core::Entity, id: AssetId) {
    let handle = engine::clip_handle(world.get_resource::<AssetServer>().as_deref(), id);
    if world.get_component::<SpriteAnimator>(entity).is_none() {
        world.add_component(entity, engine::animator_new(handle.clone()));
    }
    if let Some(mut player) = world.get_component_mut::<SpriteAnimator>(entity) {
        engine::animator_play(&mut player, handle);
    }
}

/// Bind a `SpriteAnimationClip` to an entity's `SpriteAnimator` and
/// start playback from time 0. The component is inserted on the entity when
/// it is not already present.
///
/// The animation id is resolved through the world's [`AssetServer`] so the
/// new handle is tracked by the same reference graph as everything else
/// loaded through the catalog. When no `AssetServer` resource is installed
/// (e.g. unit-test contexts) it falls back to a bare handle. `asset_id_ptr`
/// holds the UUID bytes in RFC 4122 byte order.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_animator_play(entity: FfiEntity, asset_id_ptr: IdIn<'_>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let id = match required(asset_id_ptr) {
            Ok(bytes) => AssetId::from_uuid(uuid::Uuid::from_bytes(*bytes)),
            Err(err) => return report("asset_id_ptr", err),
        };

        if is_deferred() {
            return match read_world(|world| {
                let e = acacia_core::Entity::from(entity);
                if !world.is_alive(e) {
                    set_last_error("entity is not alive");
                    return StatusCode::EntityDead;
                }
                let handle = acacia_loader::Handle::<SpriteAnimationClip>::new(id);
                if overlay_read_value(e, SPRITE_ANIMATOR_OVERLAY, |_: &SpriteAnimator| ()).is_none() {
                    let player = world
                        .get_component::<SpriteAnimator>(e)
                        .map_or_else(|| engine::animator_new(handle.clone()), |player| player.clone());
                    overlay_record_value(e, SPRITE_ANIMATOR_OVERLAY, player);
                }
                overlay_change_value(e, SPRITE_ANIMATOR_OVERLAY, |player| {
                    engine::animator_play(player, handle)
                });
                push_world_command(move |world| {
                    if world.is_alive(e) {
                        write_play(world, e, id);
                    }
                });
                StatusCode::Ok
            }) {
                Some(status) => status,
                None => {
                    set_last_error("no world pointer set");
                    StatusCode::InternalError
                }
            };
        }

        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            write_play(world, e, id);
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// Pause playback on an entity's `SpriteAnimator`. Playhead time is
/// preserved. Returns [`StatusCode::ComponentNotFound`] when the entity has
/// no player.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_animator_pause(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component::<SpriteAnimator, (), &'static str>(
            acacia_core::Entity::from(entity),
            SPRITE_ANIMATOR_OVERLAY,
            MISSING_SPRITE_ANIMATOR,
            |_| Ok(()),
            |player, ()| engine::apply_pause(player),
        )
    })
}

/// Resume playback on an entity's `SpriteAnimator` from the current
/// playhead time. Returns [`StatusCode::ComponentNotFound`] when the entity
/// has no player.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_animator_resume(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component::<SpriteAnimator, (), &'static str>(
            acacia_core::Entity::from(entity),
            SPRITE_ANIMATOR_OVERLAY,
            MISSING_SPRITE_ANIMATOR,
            |_| Ok(()),
            |player, ()| engine::apply_resume(player),
        )
    })
}

/// Set playback speed on an entity's `SpriteAnimator`. `1.0` = forward
/// normal, `< 0` = reverse, `0.0` = freeze on current frame. Returns
/// [`StatusCode::ComponentNotFound`] when the entity has no player, or
/// [`StatusCode::InvalidArgument`] when `speed` is not finite.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_animator_set_speed(entity: FfiEntity, speed: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component_with_status::<SpriteAnimator, f32, SpritePlayError>(
            acacia_core::Entity::from(entity),
            SPRITE_ANIMATOR_OVERLAY,
            MISSING_SPRITE_ANIMATOR,
            |_| engine::check_speed(speed),
            engine::apply_speed,
            refuse_sprite,
        )
    })
}

/// Move the playhead of this entity's `SpriteAnimator` to `time` seconds. A time
/// that is not finite is refused with [`StatusCode::InvalidArgument`].
/// Returns [`StatusCode::ComponentNotFound`] when the entity has no player.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_animator_seek(entity: FfiEntity, time: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component_with_status::<SpriteAnimator, f32, SpritePlayError>(
            acacia_core::Entity::from(entity),
            SPRITE_ANIMATOR_OVERLAY,
            MISSING_SPRITE_ANIMATOR,
            |_| engine::check_seek(time),
            engine::apply_seek,
            refuse_sprite,
        )
    })
}

/// Assign the clock domain driving this entity's `SpriteAnimator`.
///
/// # Safety
/// `name_ptr` must point to `name_len` readable UTF-8 bytes when `name_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_sprite_animator_set_clock(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: Caller upholds `name_ptr` pointing to `name_len` readable bytes.
        let clock = match unsafe { parse_clock_id(name_ptr, name_len) } {
            Ok(clock) => clock,
            Err(status) => return status,
        };
        write_component::<SpriteAnimator, acacia_core::ClockId, &'static str>(
            acacia_core::Entity::from(entity),
            SPRITE_ANIMATOR_OVERLAY,
            MISSING_SPRITE_ANIMATOR,
            |_| Ok(clock),
            engine::apply_clock,
        )
    })
}
