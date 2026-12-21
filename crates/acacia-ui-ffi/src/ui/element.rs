use acacia_core::Entity;
use acacia_ffi_abi::Out;
use acacia_scripting_core::{FfiEntity, StatusCode};
use acacia_ui_api::UICommandError;
use acacia_ui_mount::components::UIElement;
use acacia_ui_mount::dom::ops::{
    get_attribute, has_attribute, remove_attribute, set_attribute, set_text_content, text_content,
};
use acacia_ui_mount::dom::topology::{append_element, clone_node, remove_element};
use acacia_ui_mount::ecs_dom::ui_parent;
use acacia_ui_mount::presentation::element_of;

use super::helpers::{
    finish_bool_write, no_world_status, optional_ffi_entity, read_utf8_arg, require_out, resolve_canvas_arg,
    resolve_canvas_in_world, ui_error_status, with_instance_read, with_instance_write, write_bytes_out,
    write_entities_out,
};
use super::with_world_mut;

/// # Safety
/// `selector_ptr` must point to `selector_len` readable UTF-8 bytes when `selector_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_element_query_selector(
    canvas: FfiEntity,
    element: FfiEntity,
    selector_ptr: *const u8,
    selector_len: i32,
    out_element: Out<'_, FfiEntity>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_element", &out_element) {
            return status;
        }
        // SAFETY: caller upholds `selector_ptr` / `selector_len` contract.
        let selector = match unsafe { read_utf8_arg("selector", selector_ptr, selector_len) } {
            Ok(selector) => selector,
            Err(status) => return status,
        };
        let element_entity = Entity::from(element);
        let Some(res) = with_instance_read(canvas, Some(element_entity), |world, state| {
            let node = element_of(world, state, element_entity)?;
            Ok(state.query_selector_in(world, node, selector))
        }) else {
            return no_world_status();
        };
        match res {
            Ok(found) => {
                out_element.write(optional_ffi_entity(found));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// # Safety
/// `selector_ptr` must point to `selector_len` readable UTF-8 bytes when `selector_len > 0`,
/// and `out_elements` must point to `out_cap` writable `FfiEntity` slots when `out_cap > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_element_query_selector_all(
    canvas: FfiEntity,
    element: FfiEntity,
    selector_ptr: *const u8,
    selector_len: i32,
    out_elements: *mut FfiEntity,
    out_cap: i32,
    out_count: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller upholds `selector_ptr` / `selector_len` contract.
        let selector = match unsafe { read_utf8_arg("selector", selector_ptr, selector_len) } {
            Ok(selector) => selector,
            Err(status) => return status,
        };
        let element_entity = Entity::from(element);
        let Some(res) = with_instance_read(canvas, Some(element_entity), |world, state| {
            let node = element_of(world, state, element_entity)?;
            Ok(state.query_selector_all_in(world, node, selector).unwrap_or_default())
        }) else {
            return no_world_status();
        };
        match res {
            Ok(matches) => {
                // SAFETY: caller upholds `out_elements` / `out_cap` contract.
                unsafe { write_entities_out(&matches, out_elements, out_cap, out_count) }
            }
            Err(status) => status,
        }
    })
}

/// # Safety
/// `out_ptr` must point to `out_cap` writable bytes when `out_cap > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_element_tag_name(
    canvas: FfiEntity,
    element: FfiEntity,
    out_ptr: *mut u8,
    out_cap: i32,
    out_len: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let element_entity = Entity::from(element);
        let Some(res) = with_instance_read(canvas, Some(element_entity), |world, state| {
            let node = element_of(world, state, element_entity)?;
            let el = world.get::<UIElement>(node).ok_or(UICommandError::UnknownElement)?;
            Ok(el.tag.clone())
        }) else {
            return no_world_status();
        };
        match res {
            Ok(tag) => {
                // SAFETY: caller upholds `out_ptr` / `out_cap` contract.
                unsafe { write_bytes_out(tag.as_bytes(), out_ptr, out_cap, out_len) }
            }
            Err(status) => status,
        }
    })
}

/// # Safety
/// `out_ptr` must point to `out_cap` writable bytes when `out_cap > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_element_id(
    canvas: FfiEntity,
    element: FfiEntity,
    out_ptr: *mut u8,
    out_cap: i32,
    out_len: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let element_entity = Entity::from(element);
        let Some(res) = with_instance_read(canvas, Some(element_entity), |world, state| {
            let node = element_of(world, state, element_entity)?;
            let el = world.get::<UIElement>(node).ok_or(UICommandError::UnknownElement)?;
            Ok(el.id.clone().or_else(|| el.local_id.clone()).unwrap_or_default())
        }) else {
            return no_world_status();
        };
        match res {
            Ok(id) => {
                // SAFETY: caller upholds `out_ptr` / `out_cap` contract.
                unsafe { write_bytes_out(id.as_bytes(), out_ptr, out_cap, out_len) }
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_parent_element(
    canvas: FfiEntity,
    element: FfiEntity,
    out_parent: Out<'_, FfiEntity>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_parent", &out_parent) {
            return status;
        }
        let element_entity = Entity::from(element);
        let Some(res) = with_instance_read(canvas, Some(element_entity), |world, state| {
            let node = element_of(world, state, element_entity)?;
            Ok(ui_parent(world, state.root(), node))
        }) else {
            return no_world_status();
        };
        match res {
            Ok(parent) => {
                out_parent.write(optional_ffi_entity(parent));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_append(canvas: FfiEntity, parent: FfiEntity, child: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let parent_entity = Entity::from(parent);
        let child_entity = Entity::from(child);
        let Some(res) = with_world_mut(|world| {
            let canvas_entity = resolve_canvas_in_world(world, canvas, parent_entity)?;
            append_element(world, canvas_entity, parent_entity, child_entity).map_err(ui_error_status)
        }) else {
            return no_world_status();
        };
        match res {
            Ok(()) => StatusCode::Ok,
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_remove(canvas: FfiEntity, element: FfiEntity) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let element_entity = Entity::from(element);
        let Some(res) = with_world_mut(|world| {
            let canvas_entity = resolve_canvas_in_world(world, canvas, element_entity)?;
            remove_element(world, canvas_entity, element_entity).map_err(ui_error_status)
        }) else {
            return no_world_status();
        };
        match res {
            Ok(()) => StatusCode::Ok,
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_clone_node(
    canvas: FfiEntity,
    element: FfiEntity,
    deep: u8,
    out_element: Out<'_, FfiEntity>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_element", &out_element) {
            return status;
        }
        let element_entity = Entity::from(element);
        let Some(res) = with_world_mut(|world| {
            let canvas_entity = resolve_canvas_in_world(world, canvas, element_entity)?;
            clone_node(world, canvas_entity, element_entity, deep != 0).map_err(ui_error_status)
        }) else {
            return no_world_status();
        };
        match res {
            Ok(cloned) => {
                out_element.write(FfiEntity::from(cloned));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// # Safety
/// `out_ptr` must point to `out_cap` writable bytes when `out_cap > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_element_get_text_content(
    canvas: FfiEntity,
    element: FfiEntity,
    out_ptr: *mut u8,
    out_cap: i32,
    out_len: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let element_entity = Entity::from(element);
        let Some(res) = with_instance_read(canvas, Some(element_entity), |world, state| {
            text_content(world, state, element_entity)
        }) else {
            return no_world_status();
        };
        match res {
            Ok(text) => {
                // SAFETY: caller upholds `out_ptr` / `out_cap` contract.
                unsafe { write_bytes_out(text.as_bytes(), out_ptr, out_cap, out_len) }
            }
            Err(status) => status,
        }
    })
}

/// # Safety
/// `text_ptr` must point to `text_len` readable UTF-8 bytes when `text_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_element_set_text_content(
    canvas: FfiEntity,
    element: FfiEntity,
    text_ptr: *const u8,
    text_len: i32,
    out_changed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_changed", &out_changed) {
            return status;
        }
        // SAFETY: caller upholds `text_ptr` / `text_len` contract.
        let text = match unsafe { read_utf8_arg("text", text_ptr, text_len) } {
            Ok(text) => text,
            Err(status) => return status,
        };
        let element_entity = Entity::from(element);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_instance_write(canvas, Some(element_entity), |world, state| {
            set_text_content(world, state, element_entity, text)
        });
        finish_bool_write(
            world_res,
            |fb| fb.set_text_content(canvas_entity, element_entity, text),
            out_changed,
        )
    })
}

/// # Safety
/// `name_ptr` must point to `name_len` readable UTF-8 bytes when `name_len > 0`,
/// and `out_ptr` must point to `out_cap` writable bytes when `out_cap > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_element_get_attribute(
    canvas: FfiEntity,
    element: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out_present: Out<'_, u8>,
    out_ptr: *mut u8,
    out_cap: i32,
    out_len: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_present", &out_present) {
            return status;
        }
        if let Err(status) = require_out("out_len", &out_len) {
            return status;
        }
        // SAFETY: caller upholds `name_ptr` / `name_len` contract.
        let name = match unsafe { read_utf8_arg("name", name_ptr, name_len) } {
            Ok(name) => name,
            Err(status) => return status,
        };
        let element_entity = Entity::from(element);
        let Some(res) = with_instance_read(canvas, Some(element_entity), |world, state| {
            get_attribute(world, state, element_entity, name)
        }) else {
            return no_world_status();
        };
        match res {
            Ok(Some(value)) => {
                out_present.write(1);
                // SAFETY: caller upholds `out_ptr` / `out_cap` contract.
                unsafe { write_bytes_out(value.as_bytes(), out_ptr, out_cap, out_len) }
            }
            Ok(None) => {
                out_present.write(0);
                out_len.write(0);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// # Safety
/// `name_ptr`/`value_ptr` must point to readable UTF-8 bytes for their lengths.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_element_set_attribute(
    canvas: FfiEntity,
    element: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    value_ptr: *const u8,
    value_len: i32,
    out_changed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_changed", &out_changed) {
            return status;
        }
        // SAFETY: caller upholds `name_ptr` / `name_len` contract.
        let name = match unsafe { read_utf8_arg("name", name_ptr, name_len) } {
            Ok(name) => name,
            Err(status) => return status,
        };
        // SAFETY: caller upholds `value_ptr` / `value_len` contract.
        let value = match unsafe { read_utf8_arg("value", value_ptr, value_len) } {
            Ok(value) => value,
            Err(status) => return status,
        };
        let element_entity = Entity::from(element);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_instance_write(canvas, Some(element_entity), |world, state| {
            set_attribute(world, state, element_entity, name, value)
        });
        finish_bool_write(
            world_res,
            |fb| fb.set_attribute(canvas_entity, element_entity, name, value),
            out_changed,
        )
    })
}

/// # Safety
/// `name_ptr` must point to `name_len` readable UTF-8 bytes when `name_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_element_remove_attribute(
    canvas: FfiEntity,
    element: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out_changed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_changed", &out_changed) {
            return status;
        }
        // SAFETY: caller upholds `name_ptr` / `name_len` contract.
        let name = match unsafe { read_utf8_arg("name", name_ptr, name_len) } {
            Ok(name) => name,
            Err(status) => return status,
        };
        let element_entity = Entity::from(element);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_instance_write(canvas, Some(element_entity), |world, state| {
            remove_attribute(world, state, element_entity, name)
        });
        finish_bool_write(
            world_res,
            |fb| fb.remove_attribute(canvas_entity, element_entity, name),
            out_changed,
        )
    })
}

/// # Safety
/// `name_ptr` must point to `name_len` readable UTF-8 bytes when `name_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_element_has_attribute(
    canvas: FfiEntity,
    element: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out_present: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_present", &out_present) {
            return status;
        }
        // SAFETY: caller upholds `name_ptr` / `name_len` contract.
        let name = match unsafe { read_utf8_arg("name", name_ptr, name_len) } {
            Ok(name) => name,
            Err(status) => return status,
        };
        let element_entity = Entity::from(element);
        let Some(res) = with_instance_read(canvas, Some(element_entity), |world, state| {
            has_attribute(world, state, element_entity, name)
        }) else {
            return no_world_status();
        };
        match res {
            Ok(present) => {
                out_present.write(u8::from(present));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}
