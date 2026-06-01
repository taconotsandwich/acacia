//! FFI exports for the `AnimatedSpritePlayer` 2D component.
//!
//! Scripts drive frame-based sprite-sheet playback through these entry
//! points: bind a `SpriteAnimation` clip (by asset UUID) with
//! `acacia_animated_sprite_player_play`, then `pause`/`resume`/`set_speed`
//! and poll `just_finished` / `current_frame`. The tick system
//! (`animated_sprite_tick_system`, `Phase::Update`) advances playback and the
//! 2D render feature reads the resolved sprite at instance-emit time, so no
//! per-frame `SpriteRenderer2D.sprite` writes are needed from script.
//!
//! `play` routes the clip handle through the world's [`AssetServer`] so the
//! `Handle<SpriteAnimation>` participates in the catalog reference graph, the
//! same way [`acacia_sprite_renderer2d_set_sprite`](super::sprite_renderer)
//! resolves a `Sprite`. Unlike the sprite renderer setter, these entry points
//! **get-or-insert** the `AnimatedSpritePlayer` component, so a script can
//! attach playback to any live entity without authoring the component in the
//! scene first.

use acacia_core::AssetId;
use acacia_loader::AssetServer;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{FfiEntity, StatusCode};
use acacia_sprite::sprite_asset::SpriteAnimation;
use acacia_sprite::AnimatedSpritePlayer;

unsafe fn asset_id_from_ptr(asset_id_ptr: *const u8) -> Option<AssetId> {
    if asset_id_ptr.is_null() {
        set_last_error("null sprite animation id pointer");
        return None;
    }
    let bytes = unsafe { std::slice::from_raw_parts(asset_id_ptr, 16) };
    Some(AssetId::from_uuid(uuid::Uuid::from_bytes(
        bytes.try_into().unwrap(),
    )))
}

pub(crate) fn write_play(world: &mut acacia_ecs::World, entity: acacia_core::Entity, id: AssetId) {
    let handle = match world.get_resource::<AssetServer>() {
        Some(server) => server.load::<SpriteAnimation>(id),
        None => acacia_loader::Handle::<SpriteAnimation>::new(id),
    };
    if world
        .get_component::<AnimatedSpritePlayer>(entity)
        .is_none()
    {
        world.add_component(entity, AnimatedSpritePlayer::new(handle.clone()));
    }
    if let Some(player) = world.get_component_mut::<AnimatedSpritePlayer>(entity) {
        player.play(handle);
    }
}

pub(crate) fn write_pause(world: &mut acacia_ecs::World, entity: acacia_core::Entity) {
    if let Some(player) = world.get_component_mut::<AnimatedSpritePlayer>(entity) {
        player.pause();
    }
}

pub(crate) fn write_resume(world: &mut acacia_ecs::World, entity: acacia_core::Entity) {
    if let Some(player) = world.get_component_mut::<AnimatedSpritePlayer>(entity) {
        player.resume();
    }
}

pub(crate) fn write_speed(world: &mut acacia_ecs::World, entity: acacia_core::Entity, speed: f32) {
    if let Some(player) = world.get_component_mut::<AnimatedSpritePlayer>(entity) {
        player.set_speed(speed);
    }
}

fn defer_player_command(
    entity: FfiEntity,
    command: crate::domain_commands::DomainCommand,
) -> StatusCode {
    match acacia_scripting_core::ffi::access::read_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        crate::domain_commands::push_domain_command(command);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Bind a `SpriteAnimation` clip to an entity's `AnimatedSpritePlayer` and
/// start playback from time 0. The component is inserted on the entity when
/// it is not already present.
///
/// The animation id is resolved through the world's [`AssetServer`] so the
/// new handle is tracked by the same reference graph as everything else
/// loaded through the catalog. When no `AssetServer` resource is installed
/// (e.g. unit-test contexts) it falls back to a bare handle.
///
/// # Safety
///
/// `asset_id_ptr` must point to 16 valid UUID bytes in RFC 4122 byte order.
#[no_mangle]
pub unsafe extern "C" fn acacia_animated_sprite_player_play(
    entity: FfiEntity,
    asset_id_ptr: *const u8,
) -> StatusCode {
    let Some(id) = (unsafe { asset_id_from_ptr(asset_id_ptr) }) else {
        return StatusCode::InvalidArgument;
    };

    if acacia_scripting_core::script_commands::is_deferred() {
        return match acacia_scripting_core::ffi::access::read_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            crate::domain_commands::push_domain_command(
                crate::domain_commands::DomainCommand::PlayAnimatedSprite {
                    entity: e,
                    animation: id,
                },
            );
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
}

/// Pause playback on an entity's `AnimatedSpritePlayer`. Playhead time is
/// preserved. Returns [`StatusCode::ComponentNotFound`] when the entity has
/// no player.
#[no_mangle]
pub extern "C" fn acacia_animated_sprite_player_pause(entity: FfiEntity) -> StatusCode {
    if acacia_scripting_core::script_commands::is_deferred() {
        return defer_player_command(
            entity,
            crate::domain_commands::DomainCommand::PauseAnimatedSprite {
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
        if world.get_component::<AnimatedSpritePlayer>(e).is_none() {
            set_last_error("entity has no AnimatedSpritePlayer");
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
}

/// Resume playback on an entity's `AnimatedSpritePlayer` from the current
/// playhead time. Returns [`StatusCode::ComponentNotFound`] when the entity
/// has no player.
#[no_mangle]
pub extern "C" fn acacia_animated_sprite_player_resume(entity: FfiEntity) -> StatusCode {
    if acacia_scripting_core::script_commands::is_deferred() {
        return defer_player_command(
            entity,
            crate::domain_commands::DomainCommand::ResumeAnimatedSprite {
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
        if world.get_component::<AnimatedSpritePlayer>(e).is_none() {
            set_last_error("entity has no AnimatedSpritePlayer");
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
}

/// Set playback speed on an entity's `AnimatedSpritePlayer`. `1.0` = forward
/// normal, `< 0` = reverse, `0.0` = freeze on current frame. Returns
/// [`StatusCode::ComponentNotFound`] when the entity has no player.
#[no_mangle]
pub extern "C" fn acacia_animated_sprite_player_set_speed(
    entity: FfiEntity,
    speed: f32,
) -> StatusCode {
    if acacia_scripting_core::script_commands::is_deferred() {
        return defer_player_command(
            entity,
            crate::domain_commands::DomainCommand::SetAnimatedSpritePlayerSpeed {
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
        if world.get_component::<AnimatedSpritePlayer>(e).is_none() {
            set_last_error("entity has no AnimatedSpritePlayer");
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
}

/// Write `1` to `out` when a `LoopMode::Once` clip completed on the most
/// recent tick, `0` otherwise. Returns [`StatusCode::ComponentNotFound`] when
/// the entity has no player.
///
/// # Safety
///
/// `out` must point to at least one writable byte.
#[no_mangle]
pub unsafe extern "C" fn acacia_animated_sprite_player_just_finished(
    entity: FfiEntity,
    out: *mut u8,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null just_finished output");
        return StatusCode::InvalidArgument;
    }
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(player) = world.get_component::<AnimatedSpritePlayer>(e) else {
            set_last_error("entity has no AnimatedSpritePlayer");
            return StatusCode::ComponentNotFound;
        };
        unsafe {
            *out = u8::from(player.just_finished());
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Write the currently-resolved frame index to `out`, or `-1` when the bound
/// animation has not finished loading. Returns
/// [`StatusCode::ComponentNotFound`] when the entity has no player.
///
/// # Safety
///
/// `out` must point to a writable `i32`.
#[no_mangle]
pub unsafe extern "C" fn acacia_animated_sprite_player_current_frame(
    entity: FfiEntity,
    out: *mut i32,
) -> StatusCode {
    if out.is_null() {
        set_last_error("null current_frame output");
        return StatusCode::InvalidArgument;
    }
    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(player) = world.get_component::<AnimatedSpritePlayer>(e) else {
            set_last_error("entity has no AnimatedSpritePlayer");
            return StatusCode::ComponentNotFound;
        };
        let frame = player.current_frame().map_or(-1, |f| f as i32);
        unsafe {
            *out = frame;
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_ecs::World;
    use acacia_loader::Handle;
    use acacia_scripting_core::ffi::entity::acacia_entity_create;
    use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

    fn setup_world() -> World {
        let mut world = World::new();
        world.register_component::<AnimatedSpritePlayer>("AnimatedSpritePlayer2D");
        world
    }

    #[test]
    fn play_inserts_player_and_starts_playback() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let id = AssetId::new();
        let bytes = *id.uuid().as_bytes();

        let status = unsafe { acacia_animated_sprite_player_play(entity, bytes.as_ptr()) };
        assert_eq!(status, StatusCode::Ok);

        with_world_mut(|w| {
            let p = w
                .get_component::<AnimatedSpritePlayer>(acacia_core::Entity::from(entity))
                .expect("player inserted");
            assert!(p.is_playing());
            assert_eq!(p.time(), 0.0);
            assert_eq!(p.animation().id(), id);
        });

        clear_world_ptr();
    }

    #[test]
    fn pause_and_resume_toggle_playback() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let id = AssetId::new();
        let bytes = *id.uuid().as_bytes();
        let status = unsafe { acacia_animated_sprite_player_play(entity, bytes.as_ptr()) };
        assert_eq!(status, StatusCode::Ok);

        assert_eq!(acacia_animated_sprite_player_pause(entity), StatusCode::Ok);
        with_world_mut(|w| {
            let p = w
                .get_component::<AnimatedSpritePlayer>(acacia_core::Entity::from(entity))
                .expect("player present");
            assert!(!p.is_playing());
        });

        assert_eq!(acacia_animated_sprite_player_resume(entity), StatusCode::Ok);
        with_world_mut(|w| {
            let p = w
                .get_component::<AnimatedSpritePlayer>(acacia_core::Entity::from(entity))
                .expect("player present");
            assert!(p.is_playing());
        });

        clear_world_ptr();
    }

    #[test]
    fn set_speed_updates_player() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let id = AssetId::new();
        let bytes = *id.uuid().as_bytes();
        unsafe { acacia_animated_sprite_player_play(entity, bytes.as_ptr()) };

        assert_eq!(
            acacia_animated_sprite_player_set_speed(entity, 2.5),
            StatusCode::Ok
        );
        with_world_mut(|w| {
            let p = w
                .get_component::<AnimatedSpritePlayer>(acacia_core::Entity::from(entity))
                .expect("player present");
            assert_eq!(p.speed(), 2.5);
        });

        clear_world_ptr();
    }

    #[test]
    fn current_frame_writes_minus_one_for_unloaded_clip() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let id = AssetId::new();
        let bytes = *id.uuid().as_bytes();
        unsafe { acacia_animated_sprite_player_play(entity, bytes.as_ptr()) };

        let mut frame: i32 = 12345;
        let status =
            unsafe { acacia_animated_sprite_player_current_frame(entity, &mut frame as *mut i32) };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(frame, -1, "unloaded clip resolves to -1");

        clear_world_ptr();
    }

    #[test]
    fn just_finished_reads_pulse() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        let id = AssetId::new();
        let bytes = *id.uuid().as_bytes();
        unsafe { acacia_animated_sprite_player_play(entity, bytes.as_ptr()) };

        let mut finished: u8 = 0xAB;
        let status = unsafe {
            acacia_animated_sprite_player_just_finished(entity, &mut finished as *mut u8)
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(finished, 0, "freshly played clip has not finished");

        clear_world_ptr();
    }

    #[test]
    fn methods_report_component_not_found_without_player() {
        let mut world = setup_world();
        set_world_ptr(&mut world as *mut World);

        let entity = acacia_entity_create();
        assert_eq!(
            acacia_animated_sprite_player_pause(entity),
            StatusCode::ComponentNotFound
        );
        assert_eq!(
            acacia_animated_sprite_player_resume(entity),
            StatusCode::ComponentNotFound
        );
        assert_eq!(
            acacia_animated_sprite_player_set_speed(entity, 1.0),
            StatusCode::ComponentNotFound
        );

        let mut frame: i32 = 0;
        assert_eq!(
            unsafe { acacia_animated_sprite_player_current_frame(entity, &mut frame as *mut i32) },
            StatusCode::ComponentNotFound
        );
        let mut finished: u8 = 0;
        assert_eq!(
            unsafe {
                acacia_animated_sprite_player_just_finished(entity, &mut finished as *mut u8)
            },
            StatusCode::ComponentNotFound
        );

        // Keep an unused import honest in case `Handle` is only needed by
        // direct-construction helpers in future tests.
        let _ = Handle::<SpriteAnimation>::new(AssetId::new());

        clear_world_ptr();
    }
}
