use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::FfiEntity;
use acacia_scripting_core::StatusCode;

/// Read the entity's `GameTag` component into a caller-provided buffer.
///
/// Returns the number of UTF-8 bytes written on success. If `out_buf` is null
/// or `buf_len` is too small, returns the negated required size (e.g. -5 means
/// 5 bytes needed). Returns 0 if the entity has no `GameTag` component or is
/// dead.
///
/// # Safety
///
/// `out_buf` must point to at least `buf_len` writable bytes, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_get_tag(
    entity: FfiEntity,
    out_buf: *mut u8,
    buf_len: i32,
) -> i32 {
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            return 0;
        }
        match world.get_component::<acacia_ecs::tags::GameTag>(e) {
            Some(tag) => {
                let bytes = tag.0.as_bytes();
                if out_buf.is_null() || (buf_len as usize) < bytes.len() {
                    return -(bytes.len() as i32);
                }
                unsafe {
                    std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, bytes.len());
                }
                bytes.len() as i32
            }
            None => 0,
        }
    })
    .unwrap_or(0)
}

/// Set (or replace) the entity's `GameTag` component.
///
/// # Safety
///
/// `tag_ptr` must point to `tag_len` bytes of valid UTF-8.
#[no_mangle]
pub unsafe extern "C" fn acacia_entity_set_tag(
    entity: FfiEntity,
    tag_ptr: *const u8,
    tag_len: i32,
) -> StatusCode {
    if tag_ptr.is_null() || tag_len < 0 {
        set_last_error("invalid tag pointer or length");
        return StatusCode::InvalidArgument;
    }
    let tag_str =
        match std::str::from_utf8(unsafe { std::slice::from_raw_parts(tag_ptr, tag_len as usize) })
        {
            Ok(s) => s.to_owned(),
            Err(_) => {
                set_last_error("tag is not valid UTF-8");
                return StatusCode::InvalidArgument;
            }
        };

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        acacia_ecs::tags::GameTag::register(world);
        world.add_component(e, acacia_ecs::tags::GameTag(tag_str));
        StatusCode::Ok
    }) {
        Some(s) => s,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Get the entity's primary layer index. Returns the lowest set bit in the
/// `Layers` bitmask, or 0 if no `Layers` component is present.
#[no_mangle]
pub extern "C" fn acacia_entity_get_layer(entity: FfiEntity) -> i32 {
    with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            return 0;
        }
        match world.get_component::<acacia_ecs::tags::Layers>(e) {
            Some(layers) => layers.0.trailing_zeros() as i32,
            None => 0,
        }
    })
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
