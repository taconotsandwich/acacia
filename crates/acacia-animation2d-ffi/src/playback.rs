use acacia_animation2d::{Animator2D, SpriteAnimationClip};
use acacia_core::{AssetId, ClockId};
use acacia_loader::AssetServer;
use acacia_scripting_core::abi::{IdIn, required};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::ffi::clock::parse_clock_id;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

pub(super) fn clip_handle(world: &acacia_ecs::World, id: AssetId) -> acacia_loader::Handle<SpriteAnimationClip> {
    match world.get_resource::<AssetServer>() {
        Some(server) => server.load::<SpriteAnimationClip>(id),
        None => acacia_loader::Handle::<SpriteAnimationClip>::new(id),
    }
}

pub(crate) fn write_play(world: &mut acacia_ecs::World, entity: acacia_core::Entity, id: AssetId) {
    let handle = clip_handle(world, id);
    if world.get_component::<Animator2D>(entity).is_none() {
        world.add_component(entity, Animator2D::new(handle.clone()));
    }
    if let Some(player) = world.get_component_mut::<Animator2D>(entity) {
        player.play(handle);
    }
}

pub(crate) fn write_pause(world: &mut acacia_ecs::World, entity: acacia_core::Entity) {
    if let Some(player) = world.get_component_mut::<Animator2D>(entity) {
        player.pause();
    }
}

pub(crate) fn write_resume(world: &mut acacia_ecs::World, entity: acacia_core::Entity) {
    if let Some(player) = world.get_component_mut::<Animator2D>(entity) {
        player.resume();
    }
}

pub(crate) fn write_speed(world: &mut acacia_ecs::World, entity: acacia_core::Entity, speed: f32) {
    if let Some(player) = world.get_component_mut::<Animator2D>(entity) {
        player.set_speed(speed);
    }
}

pub(crate) fn write_clock(world: &mut acacia_ecs::World, entity: acacia_core::Entity, clock: ClockId) {
    if let Some(player) = world.get_component_mut::<Animator2D>(entity) {
        player.set_clock(clock);
    }
}

fn defer_player_command(entity: FfiEntity, command: crate::commands::Animation2dCommand) -> StatusCode {
    match acacia_scripting_core::ffi::access::read_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        acacia_scripting_ffi::domain_commands::push_domain_command(command);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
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
    acacia_scripting_core::abi::guard(|| {
        let id = match required(asset_id_ptr) {
            Ok(bytes) => AssetId::from_uuid(uuid::Uuid::from_bytes(*bytes)),
            Err(err) => return report("asset_id_ptr", err),
        };

        if acacia_scripting_core::script_commands::is_deferred() {
            return match acacia_scripting_core::ffi::access::read_world(|world| {
                let e = acacia_core::Entity::from(entity);
                if !world.is_alive(e) {
                    set_last_error("entity is not alive");
                    return StatusCode::EntityDead;
                }
                acacia_scripting_ffi::domain_commands::push_domain_command(crate::commands::Animation2dCommand::Play {
                    entity: e,
                    animation: id,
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
    acacia_scripting_core::abi::guard(|| {
        if acacia_scripting_core::script_commands::is_deferred() {
            return defer_player_command(
                entity,
                crate::commands::Animation2dCommand::Pause {
                    entity: acacia_core::Entity::from(entity),
                },
            );
        }

        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if world.get_component::<Animator2D>(e).is_none() {
                set_last_error("entity has no Animator2D");
                return StatusCode::ComponentNotFound;
            }
            write_pause(world, e);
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

/// Resume playback on an entity's `Animator2D` from the current
/// playhead time. Returns [`StatusCode::ComponentNotFound`] when the entity
/// has no player.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_resume(entity: FfiEntity) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if acacia_scripting_core::script_commands::is_deferred() {
            return defer_player_command(
                entity,
                crate::commands::Animation2dCommand::Resume {
                    entity: acacia_core::Entity::from(entity),
                },
            );
        }

        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if world.get_component::<Animator2D>(e).is_none() {
                set_last_error("entity has no Animator2D");
                return StatusCode::ComponentNotFound;
            }
            write_resume(world, e);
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

/// Set playback speed on an entity's `Animator2D`. `1.0` = forward
/// normal, `< 0` = reverse, `0.0` = freeze on current frame. Returns
/// [`StatusCode::ComponentNotFound`] when the entity has no player.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_animator2d_set_speed(entity: FfiEntity, speed: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if acacia_scripting_core::script_commands::is_deferred() {
            return defer_player_command(
                entity,
                crate::commands::Animation2dCommand::SetSpeed {
                    entity: acacia_core::Entity::from(entity),
                    speed,
                },
            );
        }

        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if world.get_component::<Animator2D>(e).is_none() {
                set_last_error("entity has no Animator2D");
                return StatusCode::ComponentNotFound;
            }
            write_speed(world, e, speed);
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
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: Caller upholds `name_ptr` pointing to `name_len` readable bytes.
        let clock = match unsafe { parse_clock_id(name_ptr, name_len) } {
            Ok(clock) => clock,
            Err(status) => return status,
        };
        if acacia_scripting_core::script_commands::is_deferred() {
            return defer_player_command(
                entity,
                crate::commands::Animation2dCommand::SetClock {
                    entity: acacia_core::Entity::from(entity),
                    clock,
                },
            );
        }

        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if world.get_component::<Animator2D>(e).is_none() {
                set_last_error("entity has no Animator2D");
                return StatusCode::ComponentNotFound;
            }
            write_clock(world, e, clock);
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
