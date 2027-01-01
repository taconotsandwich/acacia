use acacia_core::Entity;
use acacia_ffi_abi::Out;
use acacia_scripting_core::{FfiEntity, StatusCode};
use acacia_ui_api::value_codec::{
    decode_collection_key, decode_collection_keys, decode_text_ranges, encode_collection_key, encode_collection_keys,
};
use acacia_ui_mount::dom::ops::{from_selection_key, to_selection_key, with_action_sink};
use acacia_ui_mount::presentation::{
    presentation_selected_index, presentation_selected_key, presentation_selected_keys, presentation_state,
    presentation_text_selection_utf16, presentation_tree_expanded, set_presentation_selected_index,
    set_presentation_selected_key, set_presentation_selected_keys, set_presentation_state,
    set_presentation_text_ranges_utf16, set_presentation_text_selection_utf16, set_presentation_tree_expanded,
    try_presentation_replace_selection,
};

use super::helpers::{
    codec_error_status, finish_bool_write, no_world_status, read_bytes_arg, read_utf8_arg, require_out,
    resolve_canvas_arg, with_instance_read, with_instance_write, write_bytes_out,
};

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_get_selected_index(
    canvas: FfiEntity,
    element: FfiEntity,
    out_has_value: Out<'_, u8>,
    out_index: Out<'_, i64>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_has_value", &out_has_value) {
            return status;
        }
        if let Err(status) = require_out("out_index", &out_index) {
            return status;
        }
        let el = Entity::from(element);
        let Some(res) = with_instance_read(canvas, Some(el), |w, s| presentation_selected_index(w, s, el)) else {
            return no_world_status();
        };
        match res {
            Ok(Some(idx)) => {
                out_has_value.write(1);
                out_index.write(idx);
                StatusCode::Ok
            }
            Ok(None) => {
                out_has_value.write(0);
                out_index.write(0);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_set_selected_index(
    canvas: FfiEntity,
    element: FfiEntity,
    has_value: u8,
    index: i64,
    out_changed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_changed", &out_changed) {
            return status;
        }
        let opt = (has_value != 0).then_some(index);
        let el = Entity::from(element);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_instance_write(canvas, Some(el), |w, s| set_presentation_selected_index(w, s, el, opt));
        finish_bool_write(
            world_res,
            |fb| fb.set_selected_index(canvas_entity, el, opt),
            out_changed,
        )
    })
}

/// # Safety
/// `out_ptr` must point to `out_cap` writable bytes when `out_cap > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_element_get_selected_key(
    canvas: FfiEntity,
    element: FfiEntity,
    out_has_value: Out<'_, u8>,
    out_ptr: *mut u8,
    out_cap: i32,
    out_len: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_has_value", &out_has_value) {
            return status;
        }
        if let Err(status) = require_out("out_len", &out_len) {
            return status;
        }
        let el = Entity::from(element);
        let Some(res) = with_instance_read(canvas, Some(el), |w, s| presentation_selected_key(w, s, el)) else {
            return no_world_status();
        };
        match res {
            Ok(Some(key)) => {
                let api_key = from_selection_key(&key);
                let bytes = match encode_collection_key(&api_key) {
                    Ok(bytes) => bytes,
                    Err(err) => return codec_error_status(err),
                };
                out_has_value.write(1);
                // SAFETY: caller upholds `out_ptr` / `out_cap` contract.
                unsafe { write_bytes_out(&bytes, out_ptr, out_cap, out_len) }
            }
            Ok(None) => {
                out_has_value.write(0);
                out_len.write(0);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// # Safety
/// `key_ptr` must point to `key_len` readable bytes when `has_value != 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_element_set_selected_key(
    canvas: FfiEntity,
    element: FfiEntity,
    has_value: u8,
    key_ptr: *const u8,
    key_len: i32,
    out_changed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_changed", &out_changed) {
            return status;
        }
        let api_key = if has_value == 0 {
            None
        } else {
            // SAFETY: caller upholds `key_ptr` / `key_len` contract.
            let bytes = match unsafe { read_bytes_arg("key", key_ptr, key_len) } {
                Ok(bytes) => bytes,
                Err(status) => return status,
            };
            match decode_collection_key(bytes) {
                Ok(key) => Some(key),
                Err(err) => return codec_error_status(err),
            }
        };
        let el = Entity::from(element);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_instance_write(canvas, Some(el), |w, s| {
            let sel = api_key.as_ref().map(to_selection_key);
            set_presentation_selected_key(w, s, el, sel)
        });
        finish_bool_write(
            world_res,
            |fb| fb.set_selected_key(canvas_entity, el, api_key),
            out_changed,
        )
    })
}

/// # Safety
/// `out_ptr` must point to `out_cap` writable bytes when `out_cap > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_element_get_selected_keys(
    canvas: FfiEntity,
    element: FfiEntity,
    out_ptr: *mut u8,
    out_cap: i32,
    out_len: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let el = Entity::from(element);
        let Some(res) = with_instance_read(canvas, Some(el), |w, s| presentation_selected_keys(w, s, el)) else {
            return no_world_status();
        };
        match res {
            Ok(keys) => {
                let api_keys: Vec<_> = keys.iter().map(from_selection_key).collect();
                let bytes = match encode_collection_keys(&api_keys) {
                    Ok(bytes) => bytes,
                    Err(err) => return codec_error_status(err),
                };
                // SAFETY: caller upholds `out_ptr` / `out_cap` contract.
                unsafe { write_bytes_out(&bytes, out_ptr, out_cap, out_len) }
            }
            Err(status) => status,
        }
    })
}

/// # Safety
/// `keys_ptr` must point to `keys_len` readable bytes when `keys_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_element_set_selected_keys(
    canvas: FfiEntity,
    element: FfiEntity,
    keys_ptr: *const u8,
    keys_len: i32,
    out_changed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_changed", &out_changed) {
            return status;
        }
        // SAFETY: caller upholds `keys_ptr` / `keys_len` contract.
        let bytes = match unsafe { read_bytes_arg("keys", keys_ptr, keys_len) } {
            Ok(bytes) => bytes,
            Err(status) => return status,
        };
        let api_keys = match decode_collection_keys(bytes) {
            Ok(keys) => keys,
            Err(err) => return codec_error_status(err),
        };
        let el = Entity::from(element);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_instance_write(canvas, Some(el), |w, s| {
            let sel: Vec<_> = api_keys.iter().map(to_selection_key).collect();
            set_presentation_selected_keys(w, s, el, &sel)
        });
        finish_bool_write(
            world_res,
            |fb| fb.set_selected_keys(canvas_entity, el, api_keys),
            out_changed,
        )
    })
}

/// Write a text field's selection in UTF-16 code units of its value.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_get_text_selection(
    canvas: FfiEntity,
    element: FfiEntity,
    out_has_value: Out<'_, u8>,
    out_anchor: Out<'_, u32>,
    out_focus: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_has_value", &out_has_value) {
            return status;
        }
        if let Err(status) = require_out("out_anchor", &out_anchor) {
            return status;
        }
        if let Err(status) = require_out("out_focus", &out_focus) {
            return status;
        }
        let el = Entity::from(element);
        let Some(res) = with_instance_read(canvas, Some(el), |w, s| {
            Ok(presentation_text_selection_utf16(w, s, el).ok())
        }) else {
            return no_world_status();
        };
        match res {
            Ok(Some((anchor, focus))) => {
                out_has_value.write(1);
                out_anchor.write(anchor as u32);
                out_focus.write(focus as u32);
                StatusCode::Ok
            }
            Ok(None) => {
                out_has_value.write(0);
                out_anchor.write(0);
                out_focus.write(0);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// Set a text field's selection, `anchor` and `focus` in UTF-16 code units of
/// its value.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_element_set_text_selection(
    canvas: FfiEntity,
    element: FfiEntity,
    anchor: u32,
    focus: u32,
    out_changed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_changed", &out_changed) {
            return status;
        }
        let el = Entity::from(element);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_instance_write(canvas, Some(el), |w, s| {
            set_presentation_text_selection_utf16(w, s, el, anchor as usize, focus as usize)
        });
        finish_bool_write(
            world_res,
            |fb| fb.set_text_selection(canvas_entity, el, anchor, focus),
            out_changed,
        )
    })
}

/// # Safety
/// `text_ptr` must point to `text_len` readable UTF-8 bytes when `text_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_element_replace_selection(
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
        let el = Entity::from(element);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_instance_write(canvas, Some(el), |w, s| {
            let canvas_id = s.canvas;
            with_action_sink(w, |w, stream| {
                try_presentation_replace_selection(w, s, stream, canvas_id, el, text)
            })
        });
        finish_bool_write(
            world_res,
            |fb| fb.replace_selection(canvas_entity, el, text),
            out_changed,
        )
    })
}

/// Replace a text field's ranges, their ends in UTF-16 code units of its value.
///
/// # Safety
/// `ranges_ptr` must point to `ranges_len` readable bytes when `ranges_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_element_set_text_ranges(
    canvas: FfiEntity,
    element: FfiEntity,
    ranges_ptr: *const u8,
    ranges_len: i32,
    out_changed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_changed", &out_changed) {
            return status;
        }
        // SAFETY: caller upholds `ranges_ptr` / `ranges_len` contract.
        let bytes = match unsafe { read_bytes_arg("ranges", ranges_ptr, ranges_len) } {
            Ok(bytes) => bytes,
            Err(status) => return status,
        };
        let ranges = match decode_text_ranges(bytes) {
            Ok(ranges) => ranges,
            Err(err) => return codec_error_status(err),
        };
        let el = Entity::from(element);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_instance_write(canvas, Some(el), |w, s| {
            let borrowed: Vec<_> = ranges
                .iter()
                .map(|r| (r.start as usize..r.end as usize, r.class.as_str()))
                .collect();
            set_presentation_text_ranges_utf16(w, s, el, &borrowed)
        });
        finish_bool_write(
            world_res,
            |fb| fb.set_text_ranges(canvas_entity, el, ranges),
            out_changed,
        )
    })
}

/// # Safety
/// `key_ptr` must point to `key_len` readable bytes when `key_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_element_get_tree_expanded(
    canvas: FfiEntity,
    element: FfiEntity,
    key_ptr: *const u8,
    key_len: i32,
    out_expanded: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_expanded", &out_expanded) {
            return status;
        }
        // SAFETY: caller upholds `key_ptr` / `key_len` contract.
        let bytes = match unsafe { read_bytes_arg("key", key_ptr, key_len) } {
            Ok(bytes) => bytes,
            Err(status) => return status,
        };
        let api_key = match decode_collection_key(bytes) {
            Ok(key) => key,
            Err(err) => return codec_error_status(err),
        };
        let sel = to_selection_key(&api_key);
        let el = Entity::from(element);
        let Some(res) = with_instance_read(canvas, Some(el), |w, s| presentation_tree_expanded(w, s, el, &sel)) else {
            return no_world_status();
        };
        match res {
            Ok(v) => {
                out_expanded.write(u8::from(v));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// # Safety
/// `key_ptr` must point to `key_len` readable bytes when `key_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_element_set_tree_expanded(
    canvas: FfiEntity,
    element: FfiEntity,
    key_ptr: *const u8,
    key_len: i32,
    expanded: u8,
    out_changed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_changed", &out_changed) {
            return status;
        }
        // SAFETY: caller upholds `key_ptr` / `key_len` contract.
        let bytes = match unsafe { read_bytes_arg("key", key_ptr, key_len) } {
            Ok(bytes) => bytes,
            Err(status) => return status,
        };
        let api_key = match decode_collection_key(bytes) {
            Ok(key) => key,
            Err(err) => return codec_error_status(err),
        };
        let el = Entity::from(element);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_instance_write(canvas, Some(el), |w, s| {
            let sel = to_selection_key(&api_key);
            set_presentation_tree_expanded(w, s, el, &sel, expanded != 0)
        });
        finish_bool_write(
            world_res,
            |fb| fb.set_tree_expanded(canvas_entity, el, api_key, expanded != 0),
            out_changed,
        )
    })
}

/// # Safety
/// `name_ptr` must point to `name_len` readable UTF-8 bytes when `name_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_element_get_state(
    canvas: FfiEntity,
    element: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    out_active: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_active", &out_active) {
            return status;
        }
        // SAFETY: caller upholds `name_ptr` / `name_len` contract.
        let name = match unsafe { read_utf8_arg("name", name_ptr, name_len) } {
            Ok(name) => name,
            Err(status) => return status,
        };
        let el = Entity::from(element);
        let Some(res) = with_instance_read(canvas, Some(el), |w, s| presentation_state(w, s, el, name)) else {
            return no_world_status();
        };
        match res {
            Ok(active) => {
                out_active.write(u8::from(active));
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
pub unsafe extern "C" fn acacia_ui_element_set_state(
    canvas: FfiEntity,
    element: FfiEntity,
    name_ptr: *const u8,
    name_len: i32,
    enabled: u8,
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
        let el = Entity::from(element);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_instance_write(canvas, Some(el), |w, s| {
            set_presentation_state(w, s, el, name, enabled != 0)
        });
        finish_bool_write(
            world_res,
            |fb| fb.set_state(canvas_entity, el, name, enabled != 0),
            out_changed,
        )
    })
}
