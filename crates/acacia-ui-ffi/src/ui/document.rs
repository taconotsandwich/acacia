use acacia_core::Entity;
use acacia_ffi_abi::Out;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiEntity, StatusCode};
use acacia_ui_api::{UICommandError, UIFocusDirection};
use acacia_ui_mount::UIDocumentStore;
use acacia_ui_mount::dom::ops::with_action_sink;
use acacia_ui_mount::dom::topology::create_element;
use acacia_ui_mount::presentation::{clear_presentation_focus, focus_paths, move_presentation_focus};
use acacia_ui_mount::systems::hit_test::hit_test_canvas_from_window;

use super::fallback::with_dom_fallback;
use super::helpers::{
    finish_bool_write, no_world_status, optional_ffi_entity, read_utf8_arg, require_out, resolve_canvas_arg,
    ui_error_status, write_entities_out,
};
use super::{with_world, with_world_mut};

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_document_is_mounted(canvas: FfiEntity, out_mounted: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_mounted", &out_mounted) {
            return status;
        }
        let canvas_entity = resolve_canvas_arg(canvas);
        let mounted = with_world(|world| {
            world
                .get_resource::<UIDocumentStore>()
                .is_some_and(|store| store.contains(canvas_entity))
        })
        .or_else(|| with_dom_fallback(|fb| fb.is_mounted(canvas_entity)))
        .unwrap_or(false);
        out_mounted.write(u8::from(mounted));
        StatusCode::Ok
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_document_get_instance(canvas: FfiEntity, out_instance: Out<'_, u64>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_instance", &out_instance) {
            return status;
        }
        let canvas_entity = resolve_canvas_arg(canvas);
        let answer = with_world(|world| {
            let Some(store) = world.get_resource::<UIDocumentStore>() else {
                return 0;
            };
            store
                .get(canvas_entity)
                .map_or(0, |state| state.document_instance().value())
        })
        .or_else(|| with_dom_fallback(|fb| fb.document_instance(canvas_entity).map_or(0, |id| id.value())));
        match answer {
            Some(instance) => {
                out_instance.write(instance);
                StatusCode::Ok
            }
            None => no_world_status(),
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_document_root(canvas: FfiEntity, out_element: Out<'_, FfiEntity>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_element", &out_element) {
            return status;
        }
        let canvas_entity = resolve_canvas_arg(canvas);
        let answer = with_world(|world| {
            let store = world.get_resource::<UIDocumentStore>()?;
            Some(store.get(canvas_entity)?.root())
        })
        .or_else(|| with_dom_fallback(|fb| fb.root(canvas_entity)));
        match answer {
            Some(root) => {
                out_element.write(optional_ffi_entity(root));
                StatusCode::Ok
            }
            None => no_world_status(),
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_document_active_element(canvas: FfiEntity, out_element: Out<'_, FfiEntity>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_element", &out_element) {
            return status;
        }
        let canvas_entity = resolve_canvas_arg(canvas);
        let Some(active) = with_world(|world| {
            let store = world.get_resource::<UIDocumentStore>()?;
            if let Some(focused) = store.get(canvas_entity).and_then(|state| state.focused_node) {
                return Some(focused);
            }
            focus_paths(world, &store)
                .into_iter()
                .find(|path| path.contains_canvas(canvas_entity))
                .map(|path| path.focused)
        }) else {
            return no_world_status();
        };
        out_element.write(optional_ffi_entity(active));
        StatusCode::Ok
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_document_get_element(
    canvas: FfiEntity,
    element: FfiEntity,
    out_valid: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_valid", &out_valid) {
            return status;
        }
        let canvas_entity = resolve_canvas_arg(canvas);
        let element_entity = Entity::from(element);
        let answer = with_world(|world| {
            let Some(store) = world.get_resource::<UIDocumentStore>() else {
                return false;
            };
            store
                .get(canvas_entity)
                .is_some_and(|state| state.resolve(world, element_entity).is_ok())
        })
        .or_else(|| with_dom_fallback(|fb| fb.get_element(canvas_entity, element_entity)));
        match answer {
            Some(valid) => {
                out_valid.write(u8::from(valid));
                StatusCode::Ok
            }
            None => no_world_status(),
        }
    })
}

/// # Safety
/// `id_ptr` must point to `id_len` readable UTF-8 bytes when `id_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_document_get_element_by_id(
    canvas: FfiEntity,
    id_ptr: *const u8,
    id_len: i32,
    out_element: Out<'_, FfiEntity>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_element", &out_element) {
            return status;
        }
        // SAFETY: caller upholds `id_ptr` / `id_len` contract.
        let id = match unsafe { read_utf8_arg("id", id_ptr, id_len) } {
            Ok(id) => id,
            Err(status) => return status,
        };
        let canvas_entity = resolve_canvas_arg(canvas);
        let answer = with_world(|world| {
            let store = world.get_resource::<UIDocumentStore>()?;
            store.get(canvas_entity)?.get_element_by_id(world, id)
        })
        .or_else(|| with_dom_fallback(|fb| fb.get_element_by_id(canvas_entity, id)));
        match answer {
            Some(found) => {
                out_element.write(optional_ffi_entity(found));
                StatusCode::Ok
            }
            None => no_world_status(),
        }
    })
}

/// # Safety
/// `selector_ptr` must point to `selector_len` readable UTF-8 bytes when `selector_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_document_query_selector(
    canvas: FfiEntity,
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
        let canvas_entity = resolve_canvas_arg(canvas);
        let Some(found) = with_world(|world| {
            let store = world.get_resource::<UIDocumentStore>()?;
            let state = store.get(canvas_entity)?;
            state.query_selector_in(world, state.root(), selector)
        }) else {
            return no_world_status();
        };
        out_element.write(optional_ffi_entity(found));
        StatusCode::Ok
    })
}

/// # Safety
/// `selector_ptr` must point to `selector_len` readable UTF-8 bytes when `selector_len > 0`,
/// and `out_elements` must point to `out_cap` writable `FfiEntity` slots when `out_cap > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_document_query_selector_all(
    canvas: FfiEntity,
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
        let canvas_entity = resolve_canvas_arg(canvas);
        let Some(matches) = with_world(|world| {
            let Some(store) = world.get_resource::<UIDocumentStore>() else {
                return Vec::new();
            };
            let Some(state) = store.get(canvas_entity) else {
                return Vec::new();
            };
            state
                .query_selector_all_in(world, state.root(), selector)
                .unwrap_or_default()
        }) else {
            return no_world_status();
        };
        // SAFETY: caller upholds `out_elements` / `out_cap` contract.
        unsafe { write_entities_out(&matches, out_elements, out_cap, out_count) }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_document_element_from_point(
    canvas: FfiEntity,
    x: f32,
    y: f32,
    out_element: Out<'_, FfiEntity>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_element", &out_element) {
            return status;
        }
        if !x.is_finite() || !y.is_finite() {
            out_element.write(optional_ffi_entity(None));
            return StatusCode::Ok;
        }
        let canvas_entity = resolve_canvas_arg(canvas);
        let Some(found) = with_world(|world| {
            let store = world.get_resource::<UIDocumentStore>()?;
            let state = store.get(canvas_entity)?;
            hit_test_canvas_from_window(world, state, [x, y])
        }) else {
            return no_world_status();
        };
        out_element.write(optional_ffi_entity(found));
        StatusCode::Ok
    })
}

/// # Safety
/// `tag_ptr` must point to `tag_len` readable UTF-8 bytes when `tag_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_document_create_element(
    canvas: FfiEntity,
    tag_ptr: *const u8,
    tag_len: i32,
    out_element: Out<'_, FfiEntity>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_element", &out_element) {
            return status;
        }
        // SAFETY: caller upholds `tag_ptr` / `tag_len` contract.
        let tag = match unsafe { read_utf8_arg("tag", tag_ptr, tag_len) } {
            Ok(tag) => tag,
            Err(status) => return status,
        };
        let canvas_entity = resolve_canvas_arg(canvas);
        let Some(result) = with_world_mut(|world| create_element(world, canvas_entity, tag).map_err(ui_error_status))
        else {
            return no_world_status();
        };
        match result {
            Ok(entity) => {
                out_element.write(FfiEntity::from(entity));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// # Safety
/// `name_ptr` must point to `name_len` readable UTF-8 bytes when `name_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_document_resolve_state(
    name_ptr: *const u8,
    name_len: i32,
    out_state_id: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_state_id", &out_state_id) {
            return status;
        }
        // SAFETY: caller upholds `name_ptr` / `name_len` contract.
        let name = match unsafe { read_utf8_arg("name", name_ptr, name_len) } {
            Ok(name) => name,
            Err(status) => return status,
        };
        let trimmed = name.trim();
        let id = if trimmed.is_empty() {
            0
        } else {
            acacia_ui_mount::intern_custom_state(trimmed).value()
        };
        out_state_id.write(id);
        StatusCode::Ok
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_document_clear_focus(canvas: FfiEntity, out_changed: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_changed", &out_changed) {
            return status;
        }
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_world_mut(|world| {
            UIDocumentStore::with_instance_mut(world, canvas_entity, |world, state| {
                with_action_sink(world, |world, stream| {
                    clear_presentation_focus(world, state, stream, canvas_entity)
                })
            })
            .ok_or_else(|| ui_error_status(UICommandError::UnknownElement))
        });
        finish_bool_write(world_res, |fb| fb.clear_focus(canvas_entity), out_changed)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_document_move_focus(
    canvas: FfiEntity,
    direction: u32,
    out_element: Out<'_, FfiEntity>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_element", &out_element) {
            return status;
        }
        let Some(direction) = UIFocusDirection::from_u32(direction) else {
            set_last_error("invalid UIFocusDirection");
            return StatusCode::InvalidArgument;
        };
        let canvas_entity = resolve_canvas_arg(canvas);
        let Some(moved) = with_world_mut(|world| {
            UIDocumentStore::with_instance_mut(world, canvas_entity, |world, state| {
                with_action_sink(world, |world, stream| {
                    move_presentation_focus(world, state, stream, canvas_entity, direction)
                })
            })
            .ok_or_else(|| ui_error_status(UICommandError::UnknownElement))
        }) else {
            return no_world_status();
        };
        match moved {
            Ok(entity) => {
                out_element.write(optional_ffi_entity(entity));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}
