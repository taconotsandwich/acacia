//! FFI exports for the `ParallaxLayer` 2D component.
//!
//! Writes validate against `acacia_render2d::engine::check_set_*` on both
//! immediate and deferred paths, recording the typed [`ParallaxLayerError`]
//! ordinal in a thread-local slot read by [`acacia_parallax_layer_last_error`]
//! and leaving the deferred overlay and command queue untouched on failure.

use std::cell::Cell;

use acacia_core::{ClockId, ComponentTypeId, Entity};
use acacia_ffi_abi::{ArgError, In, Out, required, utf8};
use acacia_render2d::{ParallaxLayer, ParallaxLayerError, engine};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::ffi::clock::write_clock_name;
use acacia_scripting_core::script_commands::{is_deferred, push_world_command};
use acacia_scripting_core::types::FfiEntity;
use glam::Vec2;

use crate::overlays::{overlay_get_parallax_layer, overlay_record_parallax_layer};
use crate::types::FfiParallaxLayer;

pub const PARALLAX_LAYER_NO_ERROR: u8 = u8::MAX;

thread_local! {
    static LAST_PARALLAX_LAYER_ERROR: Cell<Option<ParallaxLayerError>> = const { Cell::new(None) };
}

fn clear_last_parallax_error() {
    LAST_PARALLAX_LAYER_ERROR.with(|slot| slot.set(None));
}

fn record_parallax_error(err: ParallaxLayerError) -> StatusCode {
    LAST_PARALLAX_LAYER_ERROR.with(|slot| slot.set(Some(err)));
    set_last_error(&err.to_string());
    StatusCode::InvalidArgument
}

const fn error_ordinal(err: ParallaxLayerError) -> u8 {
    match err {
        ParallaxLayerError::ScrollFactorOutOfRange => 0,
        ParallaxLayerError::RepeatSizeOutOfRange => 1,
        ParallaxLayerError::AutoscrollOutOfRange => 2,
        ParallaxLayerError::InvalidClock => 3,
        _ => u8::MAX - 1,
    }
}

enum LookupState {
    Present(ParallaxLayer),
    Absent,
}

fn lookup_parallax_layer(entity: Entity) -> Result<LookupState, StatusCode> {
    read_world(|world| {
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return Err(StatusCode::EntityDead);
        }
        let type_id = ComponentTypeId::of::<ParallaxLayer>();
        if world.component_registry().get(type_id).is_none() {
            set_last_error("ParallaxLayer component not registered (add SpritePlugin)");
            return Err(StatusCode::ComponentNotFound);
        }
        if is_deferred()
            && let Some(pending) = overlay_get_parallax_layer(entity)
        {
            return Ok(match pending.layer {
                Some(layer) => LookupState::Present(layer),
                None => LookupState::Absent,
            });
        }
        Ok(match world.get_component::<ParallaxLayer>(entity) {
            Some(layer) => LookupState::Present(*layer),
            None => LookupState::Absent,
        })
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        Err(StatusCode::InternalError)
    })
}

fn read_parallax_layer(entity: Entity) -> Result<ParallaxLayer, StatusCode> {
    match lookup_parallax_layer(entity)? {
        LookupState::Present(layer) => Ok(layer),
        LookupState::Absent => {
            set_last_error("entity has no ParallaxLayer");
            Err(StatusCode::ComponentNotFound)
        }
    }
}

fn mutate_parallax_layer<V>(
    entity: Entity,
    check: impl FnOnce(&ParallaxLayer) -> Result<V, ParallaxLayerError>,
    apply: impl Fn(&mut ParallaxLayer, V) + Send + Sync + 'static,
) -> StatusCode
where
    V: Copy + Send + Sync + 'static,
{
    let current = match read_parallax_layer(entity) {
        Ok(layer) => layer,
        Err(status) => return status,
    };
    let validated = match check(&current) {
        Ok(validated) => validated,
        Err(err) => return record_parallax_error(err),
    };
    if is_deferred() {
        let mut updated = current;
        apply(&mut updated, validated);
        overlay_record_parallax_layer(entity, Some(updated));
        push_world_command(move |world| {
            if world.is_alive(entity)
                && let Some(mut layer) = world.get_component_mut::<ParallaxLayer>(entity)
            {
                apply(&mut layer, validated);
            }
        });
        return StatusCode::Ok;
    }
    write_world(|world| {
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(mut layer) = world.get_component_mut::<ParallaxLayer>(entity) else {
            set_last_error("entity has no ParallaxLayer");
            return StatusCode::ComponentNotFound;
        };
        apply(&mut layer, validated);
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

fn layer_to_ffi(layer: &ParallaxLayer) -> FfiParallaxLayer {
    let scroll = layer.scroll_factor();
    let repeat = layer.repeat_size();
    let auto = layer.autoscroll();
    FfiParallaxLayer {
        scroll_factor_x: scroll.x,
        scroll_factor_y: scroll.y,
        repeat_size_x: repeat.x,
        repeat_size_y: repeat.y,
        autoscroll_x: auto.x,
        autoscroll_y: auto.y,
    }
}

#[derive(Clone, Copy)]
struct ValidatedScalars {
    scroll: Vec2,
    repeat: Vec2,
    autoscroll: Vec2,
}

fn check_scalars(current: &ParallaxLayer, data: FfiParallaxLayer) -> Result<ValidatedScalars, ParallaxLayerError> {
    let scroll = engine::check_set_scroll_factor(current, Vec2::new(data.scroll_factor_x, data.scroll_factor_y))?;
    let repeat = engine::check_set_repeat_size(current, Vec2::new(data.repeat_size_x, data.repeat_size_y))?;
    let autoscroll = engine::check_set_autoscroll(current, Vec2::new(data.autoscroll_x, data.autoscroll_y))?;
    Ok(ValidatedScalars {
        scroll,
        repeat,
        autoscroll,
    })
}

fn apply_scalars(target: &mut ParallaxLayer, valid: ValidatedScalars) {
    engine::apply_set_scroll_factor(target, valid.scroll);
    engine::apply_set_repeat_size(target, valid.repeat);
    engine::apply_set_autoscroll(target, valid.autoscroll);
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_parallax_layer_last_error() -> u8 {
    acacia_ffi_abi::guard(|| {
        LAST_PARALLAX_LAYER_ERROR.with(|slot| slot.get().map_or(PARALLAX_LAYER_NO_ERROR, error_ordinal))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_parallax_layer_add(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_parallax_error();
        let e = Entity::from(entity);
        match lookup_parallax_layer(e) {
            Ok(LookupState::Present(_)) => {
                set_last_error("entity already has a ParallaxLayer");
                return StatusCode::AlreadyExists;
            }
            Ok(LookupState::Absent) => {}
            Err(status) => return status,
        }
        let add = move |world: &mut acacia_ecs::World| {
            if world.is_alive(e) && world.get_component::<ParallaxLayer>(e).is_none() {
                world.add_component(e, ParallaxLayer::default());
            }
        };
        if is_deferred() {
            overlay_record_parallax_layer(e, Some(ParallaxLayer::default()));
            push_world_command(add);
        } else {
            write_world(add);
        }
        StatusCode::Ok
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_parallax_layer_remove(entity: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_parallax_error();
        let e = Entity::from(entity);
        if let Err(status) = read_parallax_layer(e) {
            return status;
        }
        let remove = move |world: &mut acacia_ecs::World| {
            world.remove_component::<ParallaxLayer>(e);
        };
        if is_deferred() {
            overlay_record_parallax_layer(e, None);
            push_world_command(remove);
        } else {
            write_world(remove);
        }
        StatusCode::Ok
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_parallax_layer_get(entity: FfiEntity, out: Out<'_, FfiParallaxLayer>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        match read_parallax_layer(Entity::from(entity)) {
            Ok(layer) => {
                out.write(layer_to_ffi(&layer));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_parallax_layer_set(entity: FfiEntity, data: In<'_, FfiParallaxLayer>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_parallax_error();
        let payload = match required(data) {
            Ok(&payload) => payload,
            Err(err) => return report("data", err),
        };
        mutate_parallax_layer(
            Entity::from(entity),
            move |current| check_scalars(current, payload),
            apply_scalars,
        )
    })
}

/// Write the clock name driving this entity's `ParallaxLayer` into `out_ptr`.
///
/// # Safety
/// `out_ptr` must point to `out_cap` writable bytes when non-empty.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_parallax_layer_get_clock(
    entity: FfiEntity,
    out_ptr: *mut u8,
    out_cap: i32,
    out_len: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_len.is_null() {
            return report("out_len", ArgError::Null { len: None });
        }
        match read_parallax_layer(Entity::from(entity)) {
            Ok(layer) => {
                // SAFETY: Caller guarantees `out_ptr` points to `out_cap` writable bytes.
                unsafe { write_clock_name(Some(engine::parallax_layer_clock_id(&layer)), out_ptr, out_cap, out_len) }
            }
            Err(status) => status,
        }
    })
}

/// Validate and assign the clock domain driving this entity's `ParallaxLayer`.
///
/// # Safety
/// `name_ptr` must point to `name_len` readable UTF-8 bytes when `name_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_parallax_layer_set_clock(
    entity: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_parallax_error();
        if name_ptr.is_null() && name_len != 0 {
            return report(
                "name_ptr",
                ArgError::Null {
                    len: usize::try_from(name_len).ok(),
                },
            );
        }
        let name = if name_len == 0 {
            ""
        } else {
            // SAFETY: Caller upholds `name_ptr` pointing to `name_len` readable bytes when `name_len != 0`.
            match unsafe { utf8(name_ptr, name_len) } {
                Ok(name) => name,
                Err(err) => return report("name_ptr", err),
            }
        };
        mutate_parallax_layer::<ClockId>(
            Entity::from(entity),
            |current| engine::check_set_clock(current, name),
            engine::apply_set_clock,
        )
    })
}

#[cfg(test)]
#[path = "tests/parallax_layer.rs"]
mod tests;
