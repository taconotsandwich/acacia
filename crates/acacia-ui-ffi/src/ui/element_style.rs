use acacia_core::Entity;
use acacia_ffi_abi::Out;
use acacia_scripting_core::{FfiEntity, StatusCode};
use acacia_ui_mount::dom::ops::{class_contains, class_replace};
use acacia_ui_mount::dom::style::{get_inline_style_property, remove_inline_style_property, set_inline_style_property};
use acacia_ui_mount::presentation::set_presentation_class;

use super::helpers::{
    finish_bool_write, no_world_status, read_utf8_arg, require_out, resolve_canvas_arg, with_instance_read,
    with_instance_write, write_bytes_out,
};

/// # Safety
/// `token_ptr` must point to `token_len` readable UTF-8 bytes when `token_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_element_class_set(
    canvas: FfiEntity,
    element: FfiEntity,
    token_ptr: *const u8,
    token_len: i32,
    enabled: u8,
    out_changed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_changed", &out_changed) {
            return status;
        }
        // SAFETY: caller upholds `token_ptr` / `token_len` contract.
        let token = match unsafe { read_utf8_arg("token", token_ptr, token_len) } {
            Ok(token) => token,
            Err(status) => return status,
        };
        let element_entity = Entity::from(element);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_instance_write(canvas, Some(element_entity), |world, state| {
            set_presentation_class(world, state, element_entity, token, enabled != 0)
        });
        finish_bool_write(
            world_res,
            |fb| fb.class_set(canvas_entity, element_entity, token, enabled != 0),
            out_changed,
        )
    })
}

/// # Safety
/// `token_ptr` must point to `token_len` readable UTF-8 bytes when `token_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_element_class_contains(
    canvas: FfiEntity,
    element: FfiEntity,
    token_ptr: *const u8,
    token_len: i32,
    out_present: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_present", &out_present) {
            return status;
        }
        // SAFETY: caller upholds `token_ptr` / `token_len` contract.
        let token = match unsafe { read_utf8_arg("token", token_ptr, token_len) } {
            Ok(token) => token,
            Err(status) => return status,
        };
        let element_entity = Entity::from(element);
        let Some(res) = with_instance_read(canvas, Some(element_entity), |world, state| {
            class_contains(world, state, element_entity, token)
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

/// # Safety
/// `old_ptr`/`new_ptr` must point to readable UTF-8 bytes for their lengths.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_element_class_replace(
    canvas: FfiEntity,
    element: FfiEntity,
    old_ptr: *const u8,
    old_len: i32,
    new_ptr: *const u8,
    new_len: i32,
    out_replaced: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_replaced", &out_replaced) {
            return status;
        }
        // SAFETY: caller upholds `old_ptr` / `old_len` contract.
        let old_token = match unsafe { read_utf8_arg("old", old_ptr, old_len) } {
            Ok(token) => token,
            Err(status) => return status,
        };
        // SAFETY: caller upholds `new_ptr` / `new_len` contract.
        let new_token = match unsafe { read_utf8_arg("new", new_ptr, new_len) } {
            Ok(token) => token,
            Err(status) => return status,
        };
        let element_entity = Entity::from(element);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_instance_write(canvas, Some(element_entity), |world, state| {
            class_replace(world, state, element_entity, old_token, new_token)
        });
        finish_bool_write(
            world_res,
            |fb| fb.class_replace(canvas_entity, element_entity, old_token, new_token),
            out_replaced,
        )
    })
}

/// # Safety
/// `prop_ptr` must point to `prop_len` readable UTF-8 bytes, and `out_ptr` to `out_cap` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_element_style_get_property(
    canvas: FfiEntity,
    element: FfiEntity,
    prop_ptr: *const u8,
    prop_len: i32,
    out_ptr: *mut u8,
    out_cap: i32,
    out_len: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: caller upholds `prop_ptr` / `prop_len` contract.
        let prop = match unsafe { read_utf8_arg("prop", prop_ptr, prop_len) } {
            Ok(prop) => prop,
            Err(status) => return status,
        };
        let element_entity = Entity::from(element);
        let Some(res) = with_instance_read(canvas, Some(element_entity), |world, state| {
            get_inline_style_property(world, state, element_entity, prop)
        }) else {
            return no_world_status();
        };
        match res {
            Ok(value) => {
                // SAFETY: caller upholds `out_ptr` / `out_cap` contract.
                unsafe { write_bytes_out(value.as_bytes(), out_ptr, out_cap, out_len) }
            }
            Err(status) => status,
        }
    })
}

/// # Safety
/// `prop_ptr`/`val_ptr` must point to readable UTF-8 bytes for their lengths.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_element_style_set_property(
    canvas: FfiEntity,
    element: FfiEntity,
    prop_ptr: *const u8,
    prop_len: i32,
    val_ptr: *const u8,
    val_len: i32,
    out_changed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_changed", &out_changed) {
            return status;
        }
        // SAFETY: caller upholds `prop_ptr` / `prop_len` contract.
        let prop = match unsafe { read_utf8_arg("prop", prop_ptr, prop_len) } {
            Ok(prop) => prop,
            Err(status) => return status,
        };
        // SAFETY: caller upholds `val_ptr` / `val_len` contract.
        let val = match unsafe { read_utf8_arg("val", val_ptr, val_len) } {
            Ok(val) => val,
            Err(status) => return status,
        };
        let element_entity = Entity::from(element);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_instance_write(canvas, Some(element_entity), |world, state| {
            set_inline_style_property(world, state, element_entity, prop, val)
        });
        finish_bool_write(
            world_res,
            |fb| fb.style_set_property(canvas_entity, element_entity, prop, val),
            out_changed,
        )
    })
}

/// # Safety
/// `prop_ptr` must point to `prop_len` readable UTF-8 bytes when `prop_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_element_style_remove_property(
    canvas: FfiEntity,
    element: FfiEntity,
    prop_ptr: *const u8,
    prop_len: i32,
    out_removed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_removed", &out_removed) {
            return status;
        }
        // SAFETY: caller upholds `prop_ptr` / `prop_len` contract.
        let prop = match unsafe { read_utf8_arg("prop", prop_ptr, prop_len) } {
            Ok(prop) => prop,
            Err(status) => return status,
        };
        let element_entity = Entity::from(element);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_instance_write(canvas, Some(element_entity), |world, state| {
            remove_inline_style_property(world, state, element_entity, prop).map(|prev| !prev.is_empty())
        });
        finish_bool_write(
            world_res,
            |fb| fb.style_remove_property(canvas_entity, element_entity, prop),
            out_removed,
        )
    })
}
