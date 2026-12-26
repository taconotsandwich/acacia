//! FFI exports for the `SortingGroup` 2D component.

use acacia_app::{SortLayer, SortOrder};
use acacia_core::{ComponentTypeId, Entity};
use acacia_ffi_abi::{ArgError, Out};
use acacia_render2d::SortingGroup;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::ffi::access::{read_world, write_world};
use acacia_scripting_core::script_commands::{is_deferred, push_world_command};
use acacia_scripting_core::types::FfiEntity;

use crate::overlays::{overlay_get_sorting_group, overlay_record_sorting_group};

fn read_sorting_group(entity: Entity) -> Result<SortingGroup, StatusCode> {
    read_world(|world| {
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return Err(StatusCode::EntityDead);
        }
        let type_id = ComponentTypeId::of::<SortingGroup>();
        if world.component_registry().get(type_id).is_none() {
            set_last_error("SortingGroup component not registered (add SpritePlugin)");
            return Err(StatusCode::ComponentNotFound);
        }
        let Some(live) = world.get_component::<SortingGroup>(entity).map(|g| *g) else {
            set_last_error("entity has no SortingGroup");
            return Err(StatusCode::ComponentNotFound);
        };
        if is_deferred()
            && let Some(pending) = overlay_get_sorting_group(entity)
        {
            return Ok(pending.group);
        }
        Ok(live)
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        Err(StatusCode::InternalError)
    })
}

fn mutate_sorting_group(entity: Entity, apply: impl Fn(&mut SortingGroup) + Send + Sync + 'static) -> StatusCode {
    let current = match read_sorting_group(entity) {
        Ok(group) => group,
        Err(status) => return status,
    };
    if is_deferred() {
        let mut updated = current;
        apply(&mut updated);
        overlay_record_sorting_group(entity, updated);
        push_world_command(move |world| {
            if world.is_alive(entity)
                && let Some(mut group) = world.get_component_mut::<SortingGroup>(entity)
            {
                apply(&mut group);
            }
        });
        return StatusCode::Ok;
    }
    write_world(|world| {
        if !world.is_alive(entity) {
            set_last_error("entity is not alive");
            return StatusCode::EntityDead;
        }
        let Some(mut group) = world.get_component_mut::<SortingGroup>(entity) else {
            set_last_error("entity has no SortingGroup");
            return StatusCode::ComponentNotFound;
        };
        apply(&mut group);
        StatusCode::Ok
    })
    .unwrap_or_else(|| {
        set_last_error("no world pointer set");
        StatusCode::InternalError
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sorting_group_get_sort_layer(entity: FfiEntity, out_value: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_value.is_null() {
            return report("out_value", ArgError::Null { len: None });
        }
        match read_sorting_group(Entity::from(entity)) {
            Ok(group) => {
                out_value.write(group.sort_layer().index());
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sorting_group_set_sort_layer(entity: FfiEntity, value: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let layer = SortLayer::new(value);
        mutate_sorting_group(Entity::from(entity), move |group| group.set_sort_layer(layer))
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sorting_group_get_sort_order(entity: FfiEntity, out_value: Out<'_, i16>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_value.is_null() {
            return report("out_value", ArgError::Null { len: None });
        }
        match read_sorting_group(Entity::from(entity)) {
            Ok(group) => {
                out_value.write(group.sort_order().value());
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sorting_group_set_sort_order(entity: FfiEntity, value: i16) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let order = SortOrder::new(value);
        mutate_sorting_group(Entity::from(entity), move |group| group.set_sort_order(order))
    })
}

#[cfg(test)]
#[path = "tests/sorting_group.rs"]
mod tests;
