use acacia_core::{Entity, Vector4};
use acacia_ffi_abi::Out;
use acacia_scripting_core::{FfiEntity, StatusCode};
use acacia_ui_api::value_codec::{
    decode_binding_writes, decode_collection_changes, decode_collection_key, decode_collection_records,
    decode_draw_items, decode_value, encode_value,
};
use acacia_ui_api::{UIBindingId, UICollectionId};
use acacia_ui_mount::dom::ops::{
    from_binding_value, to_binding_value, to_binding_write, to_collection_change, to_collection_record,
    to_selection_key, with_action_sink,
};
use acacia_ui_mount::presentation::{
    UIDrawItem, apply_presentation_bindings, apply_presentation_collection_diff, presentation_binding,
    presentation_collection, replace_presentation_collection, replace_presentation_draw_list, set_presentation_binding,
    try_presentation_collection_focus,
};

use super::helpers::{
    codec_error_status, finish_bool_write, no_world_status, optional_ffi_entity, read_bytes_arg, read_utf8_arg,
    require_out, resolve_canvas_arg, with_instance_read, with_instance_write, write_bytes_out,
};

/// # Safety
/// `out_ptr` must point to `out_cap` writable bytes when `out_cap > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_binding_get(
    canvas: FfiEntity,
    binding_id: u32,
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
        let binding = UIBindingId::new(binding_id);
        let Some(res) = with_instance_read(canvas, None, |_, s| presentation_binding(s, binding)) else {
            return no_world_status();
        };
        match res {
            Ok(Some(value)) => {
                let api_value = from_binding_value(&value);
                let bytes = match encode_value(&api_value) {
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
/// `val_ptr` must point to `val_len` readable bytes when `val_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_binding_set(
    canvas: FfiEntity,
    binding_id: u32,
    val_ptr: *const u8,
    val_len: i32,
    out_changed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_changed", &out_changed) {
            return status;
        }
        // SAFETY: caller upholds `val_ptr` / `val_len` contract.
        let bytes = match unsafe { read_bytes_arg("val", val_ptr, val_len) } {
            Ok(bytes) => bytes,
            Err(status) => return status,
        };
        let api_val = match decode_value(bytes) {
            Ok(val) => val,
            Err(err) => return codec_error_status(err),
        };
        let binding = UIBindingId::new(binding_id);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_instance_write(canvas, None, |w, s| {
            let converted = to_binding_value(&api_val)?;
            set_presentation_binding(w, s, binding, converted)
        });
        finish_bool_write(
            world_res,
            |fb| fb.set_binding(canvas_entity, binding, api_val),
            out_changed,
        )
    })
}

/// # Safety
/// `batch_ptr` must point to `batch_len` readable bytes when `batch_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_binding_apply(
    canvas: FfiEntity,
    batch_ptr: *const u8,
    batch_len: i32,
    out_changed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_changed", &out_changed) {
            return status;
        }
        // SAFETY: caller upholds `batch_ptr` / `batch_len` contract.
        let bytes = match unsafe { read_bytes_arg("batch", batch_ptr, batch_len) } {
            Ok(bytes) => bytes,
            Err(status) => return status,
        };
        let writes = match decode_binding_writes(bytes) {
            Ok(writes) => writes,
            Err(err) => return codec_error_status(err),
        };
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_instance_write(canvas, None, |w, s| {
            let converted: Vec<_> = writes.iter().map(to_binding_write).collect::<Result<Vec<_>, _>>()?;
            apply_presentation_bindings(w, s, &converted)
        });
        finish_bool_write(world_res, |fb| fb.apply_bindings(canvas_entity, writes), out_changed)
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_ui_collection_get_count(
    canvas: FfiEntity,
    collection_id: u32,
    out_count: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_count", &out_count) {
            return status;
        }
        let collection = UICollectionId::new(collection_id);
        let Some(res) = with_instance_read(canvas, None, |_, s| {
            presentation_collection(s, collection).map(|records| records.len())
        }) else {
            return no_world_status();
        };
        match res {
            Ok(count) => {
                out_count.write(count as u32);
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// # Safety
/// `records_ptr` must point to `records_len` readable bytes when `records_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_collection_replace(
    canvas: FfiEntity,
    collection_id: u32,
    records_ptr: *const u8,
    records_len: i32,
    out_changed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_changed", &out_changed) {
            return status;
        }
        // SAFETY: caller upholds `records_ptr` / `records_len` contract.
        let bytes = match unsafe { read_bytes_arg("records", records_ptr, records_len) } {
            Ok(bytes) => bytes,
            Err(status) => return status,
        };
        let records = match decode_collection_records(bytes) {
            Ok(records) => records,
            Err(err) => return codec_error_status(err),
        };
        let collection = UICollectionId::new(collection_id);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_instance_write(canvas, None, |w, s| {
            let converted: Vec<_> = records
                .iter()
                .map(to_collection_record)
                .collect::<Result<Vec<_>, _>>()?;
            replace_presentation_collection(w, s, collection, converted)
        });
        finish_bool_write(
            world_res,
            |fb| fb.replace_collection(canvas_entity, collection, records),
            out_changed,
        )
    })
}

/// # Safety
/// `changes_ptr` must point to `changes_len` readable bytes when `changes_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_collection_apply_diff(
    canvas: FfiEntity,
    collection_id: u32,
    changes_ptr: *const u8,
    changes_len: i32,
    out_changed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_changed", &out_changed) {
            return status;
        }
        // SAFETY: caller upholds `changes_ptr` / `changes_len` contract.
        let bytes = match unsafe { read_bytes_arg("changes", changes_ptr, changes_len) } {
            Ok(bytes) => bytes,
            Err(status) => return status,
        };
        let changes = match decode_collection_changes(bytes) {
            Ok(changes) => changes,
            Err(err) => return codec_error_status(err),
        };
        let collection = UICollectionId::new(collection_id);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_instance_write(canvas, None, |w, s| {
            let converted: Vec<_> = changes
                .iter()
                .map(to_collection_change)
                .collect::<Result<Vec<_>, _>>()?;
            apply_presentation_collection_diff(w, s, collection, &converted)
        });
        finish_bool_write(
            world_res,
            |fb| fb.apply_collection_diff(canvas_entity, collection, changes),
            out_changed,
        )
    })
}

/// # Safety
/// `key_ptr` and `local_ptr` must point to readable bytes for their lengths.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_collection_find_item(
    canvas: FfiEntity,
    view: FfiEntity,
    key_ptr: *const u8,
    key_len: i32,
    local_ptr: *const u8,
    local_len: i32,
    out_element: Out<'_, FfiEntity>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_element", &out_element) {
            return status;
        }
        // SAFETY: caller upholds `key_ptr` / `key_len` contract.
        let key_bytes = match unsafe { read_bytes_arg("key", key_ptr, key_len) } {
            Ok(bytes) => bytes,
            Err(status) => return status,
        };
        let api_key = match decode_collection_key(key_bytes) {
            Ok(key) => key,
            Err(err) => return codec_error_status(err),
        };
        // SAFETY: caller upholds `local_ptr` / `local_len` contract.
        let local = match unsafe { read_utf8_arg("local", local_ptr, local_len) } {
            Ok(local) => local,
            Err(status) => return status,
        };
        let sel_key = to_selection_key(&api_key);
        let view_entity = Entity::from(view);
        let Some(res) = with_instance_read(canvas, Some(view_entity), |w, s| {
            Ok(s.collection_item_handle(w, view_entity, &sel_key, local))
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
/// `key_ptr` and `local_ptr` must point to readable bytes for their lengths.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_collection_focus_item(
    canvas: FfiEntity,
    view: FfiEntity,
    key_ptr: *const u8,
    key_len: i32,
    local_ptr: *const u8,
    local_len: i32,
    out_element: Out<'_, FfiEntity>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_element", &out_element) {
            return status;
        }
        // SAFETY: caller upholds `key_ptr` / `key_len` contract.
        let key_bytes = match unsafe { read_bytes_arg("key", key_ptr, key_len) } {
            Ok(bytes) => bytes,
            Err(status) => return status,
        };
        let api_key = match decode_collection_key(key_bytes) {
            Ok(key) => key,
            Err(err) => return codec_error_status(err),
        };
        // SAFETY: caller upholds `local_ptr` / `local_len` contract.
        let local = match unsafe { read_utf8_arg("local", local_ptr, local_len) } {
            Ok(local) => local,
            Err(status) => return status,
        };
        let sel_key = to_selection_key(&api_key);
        let view_entity = Entity::from(view);
        let Some(res) = with_instance_write(canvas, Some(view_entity), |w, s| {
            let canvas_id = s.canvas;
            with_action_sink(w, |w, stream| {
                try_presentation_collection_focus(w, s, stream, canvas_id, view_entity, &sel_key, local)
            })
        }) else {
            return no_world_status();
        };
        match res {
            Ok(entity) => {
                out_element.write(FfiEntity::from(entity));
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}

/// # Safety
/// `items_ptr` must point to `items_len` readable bytes when `items_len > 0`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_ui_draw_replace(
    canvas: FfiEntity,
    element: FfiEntity,
    items_ptr: *const u8,
    items_len: i32,
    out_changed: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if let Err(status) = require_out("out_changed", &out_changed) {
            return status;
        }
        // SAFETY: caller upholds `items_ptr` / `items_len` contract.
        let bytes = match unsafe { read_bytes_arg("items", items_ptr, items_len) } {
            Ok(bytes) => bytes,
            Err(status) => return status,
        };
        let decoded = match decode_draw_items(bytes) {
            Ok(items) => items,
            Err(err) => return codec_error_status(err),
        };
        let items: Vec<UIDrawItem> = decoded
            .into_iter()
            .map(|item| UIDrawItem {
                kind: item.kind,
                fill_rule: item.fill_rule,
                bounds: Vector4::from_array(item.bounds),
                fill: acacia_core::engine::color(item.fill[0], item.fill[1], item.fill[2], item.fill[3]),
                stroke: acacia_core::engine::color(item.stroke[0], item.stroke[1], item.stroke[2], item.stroke[3]),
                stroke_width: item.stroke_width,
                font_size: item.font_size,
                data: item.data,
            })
            .collect();
        let el = Entity::from(element);
        let canvas_entity = resolve_canvas_arg(canvas);
        let world_res = with_instance_write(canvas, Some(el), |w, s| {
            replace_presentation_draw_list(w, s, el, items.clone())
        });
        finish_bool_write(
            world_res,
            |fb| fb.replace_draw_list(canvas_entity, el, items),
            out_changed,
        )
    })
}
