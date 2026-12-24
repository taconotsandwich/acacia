use acacia_animation2d::{Animator2D, SpriteAnimationClip, engine};
use acacia_core::AssetId;
use acacia_ffi_abi::{IdIn, required};
use acacia_loader::AssetServer;
use acacia_scripting_core::checked_write::write_component;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world as with_world_mut};
use acacia_scripting_core::ffi::clock::parse_clock_id;
use acacia_scripting_core::script_commands::{
    is_deferred, overlay_get_value, overlay_record_value, push_world_command,
};
use acacia_scripting_core::{FfiEntity, StatusCode, report};

use crate::{ANIMATOR2D_OVERLAY, MISSING_ANIMATOR2D};

pub(super) fn clip_handle(world: &acacia_ecs::World, id: AssetId) -> acacia_loader::Handle<SpriteAnimationClip> {
    match world.get_resource::<AssetServer>() {
        Some(server) => server.load::<SpriteAnimationClip>(id),
        None => acacia_loader::Handle::<SpriteAnimationClip>::new(id),
    }
}

pub(crate) fn write_play(world: &mut acacia_ecs::World, entity: acacia_core::Entity, id: AssetId) {
    let handle = clip_handle(world, id);
    if world.get_component::<Animator2D>(entity).is_none() {
        world.add_component(entity, engine::animator_new(handle.clone()));
    }
    if let Some(mut player) = world.get_component_mut::<Animator2D>(entity) {
        engine::animator_play(&mut player, handle);
    }
}

/// Bind a `SpriteAnimationClip` to an entity's `Animator2D` and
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
pub extern "C" fn acacia_animator2d_play(entity: FfiEntity, asset_id_ptr: IdIn<'_>) -> StatusCode {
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
                let mut current = overlay_get_value::<Animator2D>(e, ANIMATOR2D_OVERLAY)
                    .or_else(|| world.get_component::<Animator2D>(e).map(|player| player.clone()))
                    .unwrap_or_else(|| engine::animator_new(handle.clone()));
                engine::animator_play(&mut current, handle);
                overlay_record_value(e, ANIMATOR2D_OVERLAY, current);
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

/// Pause playback on an entity's `Animator2D`. Playhead time is
/// preserved. Returns [`StatusCode::ComponentNotFound`] when the entity has
/// no player.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_pause(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component::<Animator2D, (), &'static str>(
            acacia_core::Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |_| Ok(()),
            |player, ()| engine::apply_pause(player),
        )
    })
}

/// Resume playback on an entity's `Animator2D` from the current
/// playhead time. Returns [`StatusCode::ComponentNotFound`] when the entity
/// has no player.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_resume(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component::<Animator2D, (), &'static str>(
            acacia_core::Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |_| Ok(()),
            |player, ()| engine::apply_resume(player),
        )
    })
}

/// Set playback speed on an entity's `Animator2D`. `1.0` = forward
/// normal, `< 0` = reverse, `0.0` = freeze on current frame. Returns
/// [`StatusCode::ComponentNotFound`] when the entity has no player, or
/// [`StatusCode::InvalidArgument`] when `speed` is not finite.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_set_speed(entity: FfiEntity, speed: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component::<Animator2D, f32, &'static str>(
            acacia_core::Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |_| engine::check_speed(speed),
            engine::apply_speed,
        )
    })
}

/// Move the playhead of this entity's `Animator2D` to `time` seconds. A time
/// that is not finite is refused with [`StatusCode::InvalidArgument`].
/// Returns [`StatusCode::ComponentNotFound`] when the entity has no player.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_seek(entity: FfiEntity, time: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_component::<Animator2D, f32, &'static str>(
            acacia_core::Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |_| engine::check_seek(time),
            engine::apply_seek,
        )
    })
}

/// Assign the clock domain driving this entity's `Animator2D`.
///
/// # Safety
/// `name_ptr` must point to `name_len` readable UTF-8 bytes when `name_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_animator2d_set_clock(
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
        write_component::<Animator2D, acacia_core::ClockId, &'static str>(
            acacia_core::Entity::from(entity),
            ANIMATOR2D_OVERLAY,
            MISSING_ANIMATOR2D,
            |_| Ok(clock),
            engine::apply_clock,
        )
    })
}
