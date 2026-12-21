use acacia_core::Entity;
use acacia_ffi_abi::Out;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiEntity, StatusCode};
use acacia_ui_mount::dom::ops::{
    expanded, get_value_string, input_mode, read_only, set_expanded, set_input_mode, set_read_only, set_value_string,
};
use acacia_ui_mount::presentation::{
    presentation_checked, presentation_enabled, presentation_hidden, presentation_value_as_number,
    set_presentation_checked, set_presentation_enabled, set_presentation_hidden, set_presentation_value_as_number,
};

use super::helpers::{
    finish_bool_write, no_world_status, read_utf8_arg, require_out, resolve_canvas_arg, with_instance_read,
    with_instance_write, write_bytes_out,
};

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_get_hidden(
    canvas: FfiEntity,
    element: FfiEntity,
    out_value: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_value", &out_value) {
            return status;
        }
        let el = Entity::from(element);
        let Some(res) = with_instance_read(canvas, Some(el), |w, s| presentation_hidden(w, s, el)) else {
            return no_world_status();
        };
        match res {
            Ok(value) => {
                out_value.write(u8::from(value));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_set_hidden(
    canvas: FfiEntity,
    element: FfiEntity,
    value: u8,
    out_changed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_changed", &out_changed) {
            return status;
        }
        let el = Entity::from(element);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_instance_write(canvas, Some(el), |w, s| set_presentation_hidden(w, s, el, value != 0));
        finish_bool_write(
            world_res,
            |fb| fb.set_hidden(canvas_entity, el, value != 0),
            out_changed,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_get_enabled(
    canvas: FfiEntity,
    element: FfiEntity,
    out_value: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_value", &out_value) {
            return status;
        }
        let el = Entity::from(element);
        let Some(res) = with_instance_read(canvas, Some(el), |w, s| presentation_enabled(w, s, el)) else {
            return no_world_status();
        };
        match res {
            Ok(value) => {
                out_value.write(u8::from(value));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_set_enabled(
    canvas: FfiEntity,
    element: FfiEntity,
    value: u8,
    out_changed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_changed", &out_changed) {
            return status;
        }
        let el = Entity::from(element);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_instance_write(canvas, Some(el), |w, s| set_presentation_enabled(w, s, el, value != 0));
        finish_bool_write(
            world_res,
            |fb| fb.set_enabled(canvas_entity, el, value != 0),
            out_changed,
        )
    })
}

/// # Safety
/// `out_ptr` must point to `out_cap` writable bytes when `out_cap > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_element_get_value(
    canvas: FfiEntity,
    element: FfiEntity,
    out_ptr: *mut u8,
    out_cap: i32,
    out_len: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let el = Entity::from(element);
        let Some(res) = with_instance_read(canvas, Some(el), |w, s| get_value_string(w, s, el)) else {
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
/// `val_ptr` must point to `val_len` readable UTF-8 bytes when `val_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_element_set_value(
    canvas: FfiEntity,
    element: FfiEntity,
    val_ptr: *const u8,
    val_len: i32,
    out_changed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_changed", &out_changed) {
            return status;
        }
        // SAFETY: caller upholds `val_ptr` / `val_len` contract.
        let val = match unsafe { read_utf8_arg("val", val_ptr, val_len) } {
            Ok(val) => val,
            Err(status) => return status,
        };
        let el = Entity::from(element);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_instance_write(canvas, Some(el), |w, s| set_value_string(w, s, el, val));
        finish_bool_write(world_res, |fb| fb.set_value(canvas_entity, el, val), out_changed)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_get_value_as_number(
    canvas: FfiEntity,
    element: FfiEntity,
    out_has_value: Out<'_, u8>,
    out_value: Out<'_, f64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_has_value", &out_has_value) {
            return status;
        }
        if let Err(status) = require_out("out_value", &out_value) {
            return status;
        }
        let el = Entity::from(element);
        let Some(res) = with_instance_read(canvas, Some(el), |w, s| presentation_value_as_number(w, s, el)) else {
            return no_world_status();
        };
        match res {
            Ok(Some(v)) => {
                out_has_value.write(1);
                out_value.write(v);
                StatusCode::Ok
            }
            Ok(None) => {
                out_has_value.write(0);
                out_value.write(0.0);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_set_value_as_number(
    canvas: FfiEntity,
    element: FfiEntity,
    has_value: u8,
    value: f64,
    out_changed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_changed", &out_changed) {
            return status;
        }
        let opt = if has_value == 0 {
            None
        } else {
            if !value.is_finite() {
                set_last_error("valueAsNumber must be finite");
                return StatusCode::InvalidArgument;
            }
            Some(value)
        };
        let el = Entity::from(element);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_instance_write(canvas, Some(el), |w, s| set_presentation_value_as_number(w, s, el, opt));
        finish_bool_write(
            world_res,
            |fb| fb.set_value_as_number(canvas_entity, el, opt),
            out_changed,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_get_checked(
    canvas: FfiEntity,
    element: FfiEntity,
    out_value: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_value", &out_value) {
            return status;
        }
        let el = Entity::from(element);
        let Some(res) = with_instance_read(canvas, Some(el), |w, s| presentation_checked(w, s, el)) else {
            return no_world_status();
        };
        match res {
            Ok(v) => {
                out_value.write(u8::from(v));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_set_checked(
    canvas: FfiEntity,
    element: FfiEntity,
    value: u8,
    out_changed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_changed", &out_changed) {
            return status;
        }
        let el = Entity::from(element);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_instance_write(canvas, Some(el), |w, s| set_presentation_checked(w, s, el, value != 0));
        finish_bool_write(
            world_res,
            |fb| fb.set_checked(canvas_entity, el, value != 0),
            out_changed,
        )
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_get_read_only(
    canvas: FfiEntity,
    element: FfiEntity,
    out_value: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_value", &out_value) {
            return status;
        }
        let el = Entity::from(element);
        let Some(res) = with_instance_read(canvas, Some(el), |w, s| read_only(w, s, el)) else {
            return no_world_status();
        };
        match res {
            Ok(v) => {
                out_value.write(u8::from(v));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_set_read_only(
    canvas: FfiEntity,
    element: FfiEntity,
    value: u8,
    out_changed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_changed", &out_changed) {
            return status;
        }
        let el = Entity::from(element);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_instance_write(canvas, Some(el), |w, s| set_read_only(w, s, el, value != 0));
        finish_bool_write(
            world_res,
            |fb| fb.set_read_only(canvas_entity, el, value != 0),
            out_changed,
        )
    })
}

/// # Safety
/// `out_ptr` must point to `out_cap` writable bytes when `out_cap > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_element_get_input_mode(
    canvas: FfiEntity,
    element: FfiEntity,
    out_ptr: *mut u8,
    out_cap: i32,
    out_len: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let el = Entity::from(element);
        let Some(res) = with_instance_read(canvas, Some(el), |w, s| input_mode(w, s, el)) else {
            return no_world_status();
        };
        match res {
            Ok(mode) => {
                // SAFETY: caller upholds `out_ptr` / `out_cap` contract.
                unsafe { write_bytes_out(mode.as_bytes(), out_ptr, out_cap, out_len) }
            }
            Err(status) => status,
        }
    })
}

/// # Safety
/// `val_ptr` must point to `val_len` readable UTF-8 bytes when `val_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_element_set_input_mode(
    canvas: FfiEntity,
    element: FfiEntity,
    val_ptr: *const u8,
    val_len: i32,
    out_changed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_changed", &out_changed) {
            return status;
        }
        // SAFETY: caller upholds `val_ptr` / `val_len` contract.
        let val = match unsafe { read_utf8_arg("val", val_ptr, val_len) } {
            Ok(val) => val,
            Err(status) => return status,
        };
        let el = Entity::from(element);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_instance_write(canvas, Some(el), |w, s| set_input_mode(w, s, el, val));
        finish_bool_write(world_res, |fb| fb.set_input_mode(canvas_entity, el, val), out_changed)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_get_expanded(
    canvas: FfiEntity,
    element: FfiEntity,
    out_value: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_value", &out_value) {
            return status;
        }
        let el = Entity::from(element);
        let Some(res) = with_instance_read(canvas, Some(el), |w, s| expanded(w, s, el)) else {
            return no_world_status();
        };
        match res {
            Ok(v) => {
                out_value.write(u8::from(v));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_set_expanded(
    canvas: FfiEntity,
    element: FfiEntity,
    value: u8,
    out_changed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_changed", &out_changed) {
            return status;
        }
        let el = Entity::from(element);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_instance_write(canvas, Some(el), |w, s| set_expanded(w, s, el, value != 0));
        finish_bool_write(
            world_res,
            |fb| fb.set_expanded(canvas_entity, el, value != 0),
            out_changed,
        )
    })
}
