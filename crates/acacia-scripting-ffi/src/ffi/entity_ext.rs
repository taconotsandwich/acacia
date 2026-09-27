use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{
    read_component, read_world as with_world, write_world as with_world_mut,
};
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::StatusCode;

/// Get the entity's primary layer index. Returns the lowest set bit in the
/// `Layers` bitmask, or 0 if no `Layers` component is present.
#[no_mangle]
pub extern "C" fn acacia_entity_get_layer(entity: FfiEntity) -> i32 {
    let e = acacia_core::Entity::from(entity);
    read_component::<acacia_ecs::tags::Layers, _>(e, |layers| layers.0.trailing_zeros() as i32)
        .unwrap_or_default()
}

/// Set the entity's layer. Replaces the `Layers` bitmask with a single bit
/// at the given index.
#[no_mangle]
pub extern "C" fn acacia_entity_set_layer(entity: FfiEntity, layer: i32) -> StatusCode {
    if !(0..32).contains(&layer) {
        set_last_error("layer must be 0..=31");
        return StatusCode::InvalidArgument;
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        world.add_component(e, acacia_ecs::tags::Layers(1u32 << layer as u32));
        StatusCode::Ok
    }) {
        Some(s) => s,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Destroy the entity after a delay in seconds.
///
/// When `delay_seconds` is greater than zero the entity is registered for
/// delayed destruction and will be despawned after the timer expires (using
/// real/unscaled time).  A delay of zero or less falls back to an immediate
/// deferred despawn via the command buffer.
#[no_mangle]
pub extern "C" fn acacia_entity_destroy_deferred(
    entity: FfiEntity,
    delay_seconds: f32,
) -> StatusCode {
    if delay_seconds > 0.0 {
        match with_world_mut(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if crate::systems::is_entity_retiring(world, e) {
                return StatusCode::Ok;
            }
            world.push_delayed_destroy(e, delay_seconds);
            StatusCode::Ok
        }) {
            Some(s) => s,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    } else {
        match with_world(|world| {
            let e = acacia_core::Entity::from(entity);
            if !world.is_alive(e) {
                set_last_error("entity is not alive");
                return StatusCode::EntityDead;
            }
            if crate::systems::is_entity_retiring(world, e) {
                return StatusCode::Ok;
            }
            acacia_scripting_core::script_commands::push_command(
                acacia_scripting_core::script_commands::CoreCommand::Despawn(e),
            );
            StatusCode::Ok
        }) {
            Some(s) => s,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    }
}
