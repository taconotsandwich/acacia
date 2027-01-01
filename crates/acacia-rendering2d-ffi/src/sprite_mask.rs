//! FFI exports for the `SpriteMask` 2D component.
//!
//! Writes validate against `acacia_render2d::engine::check_set_alpha_cutoff`
//! before enqueueing commands, recording the typed [`SpriteMaskError`] ordinal
//! in a thread-local slot read by [`acacia_sprite_mask_last_error`].

use std::cell::Cell;

use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetId, AssetRef, ComponentTypeId, Entity};
use acacia_ffi_abi::{ArgError, IdIn, IdOut, Out, required};
use acacia_render2d::{SpriteMask, SpriteMaskError, engine};
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::script_commands::{is_deferred, push_world_command};
use acacia_scripting_core::{FfiBool, FfiEntity, StatusCode};

use crate::overlays::{
    overlay_get_sprite_mask, overlay_record_sprite_mask_alpha_cutoff, overlay_record_sprite_mask_back_sort_layer,
    overlay_record_sprite_mask_back_sort_order, overlay_record_sprite_mask_front_sort_layer,
    overlay_record_sprite_mask_front_sort_order, overlay_record_sprite_mask_is_custom_range_active,
    overlay_record_sprite_mask_sprite,
};
use crate::sprite_renderer::{bool_from_ffi, sprite_handle};

pub const SPRITE_MASK_NO_ERROR: u8 = u8::MAX;

thread_local! {
    static LAST_SPRITE_MASK_ERROR: Cell<Option<SpriteMaskError>> = const { Cell::new(None) };
}

fn clear_last_sprite_mask_error() {
    LAST_SPRITE_MASK_ERROR.with(|slot| slot.set(None));
}

fn record_sprite_mask_error(err: SpriteMaskError) -> StatusCode {
    LAST_SPRITE_MASK_ERROR.with(|slot| slot.set(Some(err)));
    set_last_error(&err.to_string());
    StatusCode::InvalidArgument
}

const fn error_ordinal(err: SpriteMaskError) -> u8 {
    match err {
        SpriteMaskError::AlphaCutoffOutOfRange => 0,
        _ => u8::MAX - 1,
    }
}

fn read_sprite_mask(entity: Entity) -> Result<SpriteMask, StatusCode> {
    read_world(|world| {
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return Err(StatusCode::EntityDead);
        }
        let type_id = ComponentTypeId::of::<SpriteMask>();
        if world.component_registry().get(type_id).is_none() {
            set_last_error("SpriteMask component not registered (add SpritePlugin)");
            return Err(StatusCode::ComponentNotFound);
        }
        let Some(mut mask) = world.get_component::<SpriteMask>(entity).map(|m| m.clone()) else {
            set_last_error("entity has no SpriteMask");
            return Err(StatusCode::ComponentNotFound);
        };
        if let Some(pending) = is_deferred().then(|| overlay_get_sprite_mask(entity)).flatten() {
            if let Some(sprite) = pending.sprite {
                mask.set_sprite(AssetRef::new(sprite));
            }
            if let Some(cutoff) = pending.alpha_cutoff {
                engine::apply_set_alpha_cutoff(&mut mask, cutoff);
            }
            if let Some(active) = pending.is_custom_range_active {
                mask.set_is_custom_range_active(active);
            }
            if let Some(layer) = pending.front_sort_layer {
                mask.set_front_sort_layer(layer);
            }
            if let Some(order) = pending.front_sort_order {
                mask.set_front_sort_order(order);
            }
            if let Some(layer) = pending.back_sort_layer {
                mask.set_back_sort_layer(layer);
            }
            if let Some(order) = pending.back_sort_order {
                mask.set_back_sort_order(order);
            }
        }
        Ok(mask)
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        Err(StatusCode::InternalError)
    })
}

fn write_property<T>(
    entity: FfiEntity,
    out: Out<'_, T>,
    name: &'static str,
    read: impl FnOnce(&SpriteMask) -> T,
) -> StatusCode {
    if out.is_null() {
        return report(name, ArgError::Null { len: None });
    }
    match read_sprite_mask(Entity::from(entity)) {
        Ok(mask) => {
            out.write(read(&mask));
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

fn update_sprite_mask(
    entity: FfiEntity,
    record: impl FnOnce(Entity),
    update: impl FnOnce(&mut SpriteMask) + Send + Sync + 'static,
) -> StatusCode {
    clear_last_sprite_mask_error();
    let e = Entity::from(entity);
    if let Err(status) = read_sprite_mask(e) {
        return status;
    }
    let write = move |world: &mut acacia_ecs::World| {
        if let Some(mut mask) = world.get_component_mut::<SpriteMask>(e) {
            update(&mut mask);
        }
    };
    if is_deferred() {
        record(e);
        push_world_command(write);
    } else {
        write_world(write);
    }
    StatusCode::Ok
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_mask_last_error() -> u8 {
    acacia_ffi_abi::guard(|| LAST_SPRITE_MASK_ERROR.with(|slot| slot.get().map_or(SPRITE_MASK_NO_ERROR, error_ordinal)))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_mask_get_sprite(entity: FfiEntity, out_asset_id_ptr: IdOut<'_>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_asset_id_ptr.is_null() {
            return report("out_asset_id_ptr", ArgError::Null { len: None });
        }
        match read_sprite_mask(Entity::from(entity)) {
            Ok(mask) => {
                out_asset_id_ptr.write(*mask.sprite().id().value().as_bytes());
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_mask_set_sprite(entity: FfiEntity, asset_id_ptr: IdIn<'_>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_sprite_mask_error();
        let bytes = match required(asset_id_ptr) {
            Ok(bytes) => bytes,
            Err(err) => return report("asset_id_ptr", err),
        };
        let id = AssetId::from_uuid(uuid::Uuid::from_bytes(*bytes));
        let e = Entity::from(entity);
        if let Err(status) = read_sprite_mask(e) {
            return status;
        }
        let write = move |world: &mut acacia_ecs::World| {
            if world.is_alive(e) {
                let handle = if id.value().is_nil() {
                    acacia_loader::Handle::new(AssetId::NIL)
                } else {
                    sprite_handle(world, id)
                };
                if let Some(mut mask) = world.get_component_mut::<SpriteMask>(e) {
                    acacia_render2d::engine::sprite_mask_set_handle(&mut mask, handle);
                }
            }
        };
        if is_deferred() {
            overlay_record_sprite_mask_sprite(e, id);
            push_world_command(write);
        } else {
            write_world(write);
        }
        StatusCode::Ok
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_mask_get_alpha_cutoff(entity: FfiEntity, out_value: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| write_property(entity, out_value, "out_value", SpriteMask::alpha_cutoff))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_mask_set_alpha_cutoff(entity: FfiEntity, value: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_sprite_mask_error();
        let e = Entity::from(entity);
        let current = match read_sprite_mask(e) {
            Ok(mask) => mask,
            Err(status) => return status,
        };
        let validated = match engine::check_set_alpha_cutoff(&current, value) {
            Ok(v) => v,
            Err(err) => return record_sprite_mask_error(err),
        };
        let write = move |world: &mut acacia_ecs::World| {
            if world.is_alive(e)
                && let Some(mut mask) = world.get_component_mut::<SpriteMask>(e)
            {
                engine::apply_set_alpha_cutoff(&mut mask, validated);
            }
        };
        if is_deferred() {
            overlay_record_sprite_mask_alpha_cutoff(e, validated);
            push_world_command(write);
        } else {
            write_world(write);
        }
        StatusCode::Ok
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_mask_get_is_custom_range_active(
    entity: FfiEntity,
    out_value: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_property(entity, out_value, "out_value", |mask| {
            u8::from(mask.is_custom_range_active())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_mask_set_is_custom_range_active(entity: FfiEntity, value: FfiBool) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let active = match bool_from_ffi(value, "is_custom_range_active") {
            Ok(v) => v,
            Err(status) => return status,
        };
        update_sprite_mask(
            entity,
            |e| overlay_record_sprite_mask_is_custom_range_active(e, active),
            move |mask| mask.set_is_custom_range_active(active),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_mask_get_front_sort_layer(entity: FfiEntity, out_value: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| write_property(entity, out_value, "out_value", |mask| mask.front_sort_layer().index()))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_mask_set_front_sort_layer(entity: FfiEntity, value: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let layer = SortLayer::new(value);
        update_sprite_mask(
            entity,
            |e| overlay_record_sprite_mask_front_sort_layer(e, layer),
            move |mask| mask.set_front_sort_layer(layer),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_mask_get_front_sort_order(entity: FfiEntity, out_value: Out<'_, i16>) -> StatusCode {
    acacia_ffi_abi::guard(|| write_property(entity, out_value, "out_value", |mask| mask.front_sort_order().value()))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_mask_set_front_sort_order(entity: FfiEntity, value: i16) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let order = SortOrder::new(value);
        update_sprite_mask(
            entity,
            |e| overlay_record_sprite_mask_front_sort_order(e, order),
            move |mask| mask.set_front_sort_order(order),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_mask_get_back_sort_layer(entity: FfiEntity, out_value: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| write_property(entity, out_value, "out_value", |mask| mask.back_sort_layer().index()))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_mask_set_back_sort_layer(entity: FfiEntity, value: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let layer = SortLayer::new(value);
        update_sprite_mask(
            entity,
            |e| overlay_record_sprite_mask_back_sort_layer(e, layer),
            move |mask| mask.set_back_sort_layer(layer),
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_mask_get_back_sort_order(entity: FfiEntity, out_value: Out<'_, i16>) -> StatusCode {
    acacia_ffi_abi::guard(|| write_property(entity, out_value, "out_value", |mask| mask.back_sort_order().value()))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_mask_set_back_sort_order(entity: FfiEntity, value: i16) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let order = SortOrder::new(value);
        update_sprite_mask(
            entity,
            |e| overlay_record_sprite_mask_back_sort_order(e, order),
            move |mask| mask.set_back_sort_order(order),
        )
    })
}

#[cfg(test)]
#[path = "tests/sprite_mask.rs"]
mod tests;
