use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::script_commands::push_world_command;
use acacia_scripting_core::{FfiBool, FfiEntity, StatusCode};

use crate::{SpriteRenderer2D, FLAG_FLIP_X, FLAG_FLIP_Y, FLAG_VISIBLE};

use super::{bool_from_ffi, FFI_ERROR_BOOL, FFI_ERROR_I32};

/// Set the horizontal flip flag on an entity's `SpriteRenderer2D` component.
///
/// `flip` must be 0 or 1 (`FfiBool::TRUE` = flipped). The renderer's
/// world anchor is unchanged — only the sprite UVs swap — so child entities
/// and physics colliders stay put. Mirrors the C# setter
/// `SpriteRenderer2D.FlipX = ...`.
#[no_mangle]
pub extern "C" fn acacia_render2d_sprite_renderer2d_set_flip_x(
    entity: FfiEntity,
    flip: FfiBool,
) -> StatusCode {
    let flip = match bool_from_ffi(flip, "flip_x") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        let e = acacia_core::Entity::from(entity);
        acacia_scripting_core::script_commands::overlay_record_sprite_renderer_flip_x(e, flip);
        push_world_command(move |world| {
            if world.is_alive(e) {
                if let Some(renderer) = world.get_component_mut::<SpriteRenderer2D>(e) {
                    renderer.flags.set(FLAG_FLIP_X, flip);
                }
            }
        });
        return StatusCode::Ok;
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(renderer) = world.get_component_mut::<SpriteRenderer2D>(e) else {
            set_last_error("entity has no SpriteRenderer2D");
            return StatusCode::ComponentNotFound;
        };
        renderer.flags.set(FLAG_FLIP_X, flip);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Read the horizontal flip flag from an entity's `SpriteRenderer2D` component.
///
/// Returns `FfiBool(u8::MAX)` if the entity is dead, missing the component,
/// or no world pointer is installed.
#[no_mangle]
pub extern "C" fn acacia_render2d_sprite_renderer2d_get_flip_x(entity: FfiEntity) -> FfiBool {
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return FFI_ERROR_BOOL;
        }
        let Some(renderer) = world.get_component::<SpriteRenderer2D>(e) else {
            set_last_error("entity has no SpriteRenderer2D");
            return FFI_ERROR_BOOL;
        };
        if acacia_scripting_core::script_commands::is_deferred() {
            if let Some(pending) =
                acacia_scripting_core::script_commands::overlay_get_sprite_renderer(e)
            {
                if let Some(flip) = pending.flip_x {
                    return FfiBool::from(flip);
                }
            }
        }
        FfiBool::from(renderer.flip_x())
    }) {
        Some(value) => value,
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR_BOOL
        }
    }
}

/// Set the vertical flip flag on an entity's `SpriteRenderer2D` component.
///
/// Same semantics as [`acacia_render2d_sprite_renderer2d_set_flip_x`] — mirrors the C#
/// setter `SpriteRenderer2D.FlipY = ...`.
#[no_mangle]
pub extern "C" fn acacia_render2d_sprite_renderer2d_set_flip_y(
    entity: FfiEntity,
    flip: FfiBool,
) -> StatusCode {
    let flip = match bool_from_ffi(flip, "flip_y") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        let e = acacia_core::Entity::from(entity);
        acacia_scripting_core::script_commands::overlay_record_sprite_renderer_flip_y(e, flip);
        push_world_command(move |world| {
            if world.is_alive(e) {
                if let Some(renderer) = world.get_component_mut::<SpriteRenderer2D>(e) {
                    renderer.flags.set(FLAG_FLIP_Y, flip);
                }
            }
        });
        return StatusCode::Ok;
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(renderer) = world.get_component_mut::<SpriteRenderer2D>(e) else {
            set_last_error("entity has no SpriteRenderer2D");
            return StatusCode::ComponentNotFound;
        };
        renderer.flags.set(FLAG_FLIP_Y, flip);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Read the vertical flip flag from an entity's `SpriteRenderer2D` component.
///
/// Returns `FfiBool(u8::MAX)` if the entity is dead, missing the component,
/// or no world pointer is installed.
#[no_mangle]
pub extern "C" fn acacia_render2d_sprite_renderer2d_get_flip_y(entity: FfiEntity) -> FfiBool {
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return FFI_ERROR_BOOL;
        }
        let Some(renderer) = world.get_component::<SpriteRenderer2D>(e) else {
            set_last_error("entity has no SpriteRenderer2D");
            return FFI_ERROR_BOOL;
        };
        if acacia_scripting_core::script_commands::is_deferred() {
            if let Some(pending) =
                acacia_scripting_core::script_commands::overlay_get_sprite_renderer(e)
            {
                if let Some(flip) = pending.flip_y {
                    return FfiBool::from(flip);
                }
            }
        }
        FfiBool::from(renderer.flip_y())
    }) {
        Some(value) => value,
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR_BOOL
        }
    }
}

/// Set the visibility flag on an entity's `SpriteRenderer2D` component.
///
/// This only controls sprite emission; it does not disable the entity, scripts,
/// child nodes, physics, or animation state.
#[no_mangle]
pub extern "C" fn acacia_render2d_sprite_renderer2d_set_visible(
    entity: FfiEntity,
    visible: FfiBool,
) -> StatusCode {
    let visible = match bool_from_ffi(visible, "visible") {
        Ok(value) => value,
        Err(status) => return status,
    };
    if acacia_scripting_core::script_commands::is_deferred() {
        let e = acacia_core::Entity::from(entity);
        acacia_scripting_core::script_commands::overlay_record_sprite_renderer_visible(e, visible);
        push_world_command(move |world| {
            if world.is_alive(e) {
                if let Some(renderer) = world.get_component_mut::<SpriteRenderer2D>(e) {
                    renderer.flags.set(FLAG_VISIBLE, visible);
                }
            }
        });
        return StatusCode::Ok;
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(renderer) = world.get_component_mut::<SpriteRenderer2D>(e) else {
            set_last_error("entity has no SpriteRenderer2D");
            return StatusCode::ComponentNotFound;
        };
        renderer.flags.set(FLAG_VISIBLE, visible);
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// Read the visibility flag from an entity's `SpriteRenderer2D` component.
///
/// Returns `FfiBool(u8::MAX)` if the entity is dead, missing the component,
/// or no world pointer is installed.
#[no_mangle]
pub extern "C" fn acacia_render2d_sprite_renderer2d_get_visible(entity: FfiEntity) -> FfiBool {
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return FFI_ERROR_BOOL;
        }
        let Some(renderer) = world.get_component::<SpriteRenderer2D>(e) else {
            set_last_error("entity has no SpriteRenderer2D");
            return FFI_ERROR_BOOL;
        };
        if acacia_scripting_core::script_commands::is_deferred() {
            if let Some(pending) =
                acacia_scripting_core::script_commands::overlay_get_sprite_renderer(e)
            {
                if let Some(visible) = pending.visible {
                    return FfiBool::from(visible);
                }
            }
        }
        FfiBool::from(renderer.is_visible())
    }) {
        Some(value) => value,
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR_BOOL
        }
    }
}

#[no_mangle]
pub extern "C" fn acacia_render2d_sprite_renderer2d_set_sorting_order(
    entity: FfiEntity,
    order: i32,
) -> StatusCode {
    if order < i16::MIN as i32 || order > i16::MAX as i32 {
        set_last_error("sorting order must fit in i16");
        return StatusCode::InvalidArgument;
    }
    let order = order as i16;
    if acacia_scripting_core::script_commands::is_deferred() {
        let e = acacia_core::Entity::from(entity);
        acacia_scripting_core::script_commands::overlay_record_sprite_renderer_order(e, order);
        push_world_command(move |world| {
            if world.is_alive(e) {
                if let Some(renderer) = world.get_component_mut::<SpriteRenderer2D>(e) {
                    renderer.order_in_layer = order;
                }
            }
        });
        return StatusCode::Ok;
    }

    match with_world_mut(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(renderer) = world.get_component_mut::<SpriteRenderer2D>(e) else {
            set_last_error("entity has no SpriteRenderer2D");
            return StatusCode::ComponentNotFound;
        };
        renderer.order_in_layer = order;
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[no_mangle]
pub extern "C" fn acacia_render2d_sprite_renderer2d_get_sorting_order(entity: FfiEntity) -> i32 {
    match with_world(|world| {
        let e = acacia_core::Entity::from(entity);
        if !world.is_alive(e) {
            set_last_error("entity is not alive");
            return FFI_ERROR_I32;
        }
        let Some(renderer) = world.get_component::<SpriteRenderer2D>(e) else {
            set_last_error("entity has no SpriteRenderer2D");
            return FFI_ERROR_I32;
        };
        if acacia_scripting_core::script_commands::is_deferred() {
            if let Some(pending) =
                acacia_scripting_core::script_commands::overlay_get_sprite_renderer(e)
            {
                if let Some(order) = pending.order_in_layer {
                    return order as i32;
                }
            }
        }
        renderer.order_in_layer as i32
    }) {
        Some(value) => value,
        None => {
            set_last_error("no world pointer set");
            FFI_ERROR_I32
        }
    }
}
