use std::mem::MaybeUninit;

use acacia_binary::{Table, Value};
use acacia_core::AssetId;
use acacia_ffi_abi::{Out, copy_exact, query_out_slice, slice, utf8};
use acacia_render::config::{
    RenderConfigError, insert_renderer_feature, move_renderer_feature, remove_renderer_feature, renderer_feature_count,
    renderer_feature_info, renderer_setting_schema, set_renderer_feature_enabled, set_renderer_feature_setting,
};
use acacia_render::feature::AcaciaRenderFeatureInfo;
use acacia_render::{CameraSourceKind, RenderPassEvent};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{StatusCode, report};

pub(super) fn parse_kind(kind: u32) -> Result<CameraSourceKind, StatusCode> {
    match kind {
        0 => Ok(CameraSourceKind::Camera3D),
        1 => Ok(CameraSourceKind::Camera2D),
        _ => {
            set_last_error(&format!("invalid camera source kind {kind}; expected 0 or 1"));
            Err(StatusCode::InvalidArgument)
        }
    }
}

/// # Safety
///
/// `ptr` is null (meaning the kind's default renderer) or points to 16 readable bytes.
pub(super) unsafe fn parse_renderer_id(ptr: *const u8) -> Result<Option<AssetId>, StatusCode> {
    if ptr.is_null() {
        return Ok(None);
    }
    // SAFETY: caller guarantees `ptr` points to 16 readable bytes when non-null.
    let bytes = match unsafe { slice(ptr, 16) } {
        Ok(bytes) => bytes,
        Err(err) => return Err(report("renderer_id_ptr", err)),
    };
    let mut array = [0_u8; 16];
    array.copy_from_slice(bytes);
    let id = acacia_core::engine::asset_id_from_bytes(array);
    Ok((id != AssetId::NIL).then_some(id))
}

pub(super) fn parse_event(event: &str) -> Result<Option<RenderPassEvent>, StatusCode> {
    if event.is_empty() {
        return Ok(None);
    }
    acacia_binary::from_value::<RenderPassEvent>(Value::String(event.to_owned()))
        .map(Some)
        .map_err(|err| {
            set_last_error(&format!("unknown render pass event \"{event}\": {err}"));
            StatusCode::InvalidArgument
        })
}

fn parse_enabled(enabled: u8) -> Result<bool, StatusCode> {
    match enabled {
        0 => Ok(false),
        1 => Ok(true),
        _ => {
            set_last_error("enabled must be 0 or 1");
            Err(StatusCode::InvalidArgument)
        }
    }
}

pub(super) fn config_error_status(err: RenderConfigError) -> StatusCode {
    set_last_error(&err.to_string());
    match err {
        RenderConfigError::MissingPipeline | RenderConfigError::MissingConstructorRegistry => StatusCode::NotReady,
        RenderConfigError::RendererNotFound { .. } | RenderConfigError::FeatureNotFound { .. } => {
            StatusCode::ReferenceNotFound
        }
        _ => StatusCode::InvalidArgument,
    }
}

fn copy_feature_text(
    kind: CameraSourceKind,
    renderer: Option<AssetId>,
    index: i32,
    out: &mut [MaybeUninit<u8>],
    text: fn(&AcaciaRenderFeatureInfo) -> &str,
) -> i32 {
    if index < 0 {
        return 0;
    }
    with_world(|world| {
        let Some(info) = renderer_feature_info(world, kind, renderer) else {
            return 0;
        };
        let idx = index as usize;
        if idx >= info.len() {
            return 0;
        }
        let copied = copy_exact(out, text(&info[idx]).as_bytes());
        if copied.is_complete() {
            copied.required as i32
        } else {
            -(copied.required as i32)
        }
    })
    .unwrap_or(0)
}

/// Get the number of features in the addressed renderer.
///
/// # Safety
///
/// `renderer_id_ptr` is null or points to 16 readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_renderer_get_feature_count(kind: u32, renderer_id_ptr: *const u8) -> i32 {
    acacia_ffi_abi::guard(|| {
        let Ok(kind) = parse_kind(kind) else {
            return 0;
        };
        // SAFETY: caller guarantees `renderer_id_ptr` is null or 16 readable bytes.
        let Ok(renderer) = (unsafe { parse_renderer_id(renderer_id_ptr) }) else {
            return 0;
        };
        with_world(|world| renderer_feature_count(world, kind, renderer) as i32).unwrap_or(0)
    })
}

/// Read the feature ID string at `index` into a caller-provided buffer.
///
/// Returns bytes written on success. If `out_buf` is null or `buf_len` is too
/// small, returns the negated required size. Returns 0 if `index` is out of range.
///
/// # Safety
///
/// `renderer_id_ptr` is null or points to 16 readable bytes.
/// `out_buf` points to `buf_len` writable bytes, or is null.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_renderer_get_feature_id(
    kind: u32,
    renderer_id_ptr: *const u8,
    index: i32,
    out_buf: *mut u8,
    buf_len: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        let Ok(kind) = parse_kind(kind) else {
            return 0;
        };
        // SAFETY: caller guarantees `renderer_id_ptr` is null or 16 readable bytes.
        let Ok(renderer) = (unsafe { parse_renderer_id(renderer_id_ptr) }) else {
            return 0;
        };
        // SAFETY: C# passes `out_buf` as `buf_len` writable bytes, or null to query the size.
        let out = match unsafe { query_out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                return 0;
            }
        };
        copy_feature_text(kind, renderer, index, out, |info| info.id)
    })
}

/// Read the feature display name at `index` into a caller-provided buffer.
///
/// # Safety
///
/// `renderer_id_ptr` is null or points to 16 readable bytes.
/// `out_buf` points to `buf_len` writable bytes, or is null.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_renderer_get_feature_name(
    kind: u32,
    renderer_id_ptr: *const u8,
    index: i32,
    out_buf: *mut u8,
    buf_len: i32,
) -> i32 {
    acacia_ffi_abi::guard(|| {
        let Ok(kind) = parse_kind(kind) else {
            return 0;
        };
        // SAFETY: caller guarantees `renderer_id_ptr` is null or 16 readable bytes.
        let Ok(renderer) = (unsafe { parse_renderer_id(renderer_id_ptr) }) else {
            return 0;
        };
        // SAFETY: C# passes `out_buf` as `buf_len` writable bytes, or null to query the size.
        let out = match unsafe { query_out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                return 0;
            }
        };
        copy_feature_text(kind, renderer, index, out, |info| info.name.as_str())
    })
}

/// Get whether the feature at `index` in the addressed renderer is enabled (1) or disabled (0).
///
/// # Safety
///
/// `renderer_id_ptr` is null or points to 16 readable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_renderer_get_feature_enabled(kind: u32, renderer_id_ptr: *const u8, index: i32) -> u8 {
    acacia_ffi_abi::guard(|| {
        if index < 0 {
            return 0;
        }
        let Ok(kind) = parse_kind(kind) else {
            return 0;
        };
        // SAFETY: caller guarantees `renderer_id_ptr` is null or 16 readable bytes.
        let Ok(renderer) = (unsafe { parse_renderer_id(renderer_id_ptr) }) else {
            return 0;
        };
        with_world(|world| {
            let Some(info) = renderer_feature_info(world, kind, renderer) else {
                return 0;
            };
            let idx = index as usize;
            if idx >= info.len() {
                return 0;
            }
            if info[idx].enabled { 1 } else { 0 }
        })
        .unwrap_or(0)
    })
}

/// Set a feature's enabled state by its stable ID string on the addressed renderer.
///
/// # Safety
///
/// `renderer_id_ptr` is null or points to 16 readable bytes.
/// `id_ptr` points to `id_len` readable bytes, or `id_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_renderer_set_feature_enabled(
    kind: u32,
    renderer_id_ptr: *const u8,
    id_ptr: *const u8,
    id_len: i32,
    enabled: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let kind = match parse_kind(kind) {
            Ok(kind) => kind,
            Err(status) => return status,
        };
        // SAFETY: caller guarantees `renderer_id_ptr` is null or 16 readable bytes.
        let renderer = match unsafe { parse_renderer_id(renderer_id_ptr) } {
            Ok(renderer) => renderer,
            Err(status) => return status,
        };
        // SAFETY: C# passes `id_ptr` as `id_len` readable UTF-8 bytes.
        let id_str = match unsafe { utf8(id_ptr, id_len) } {
            Ok(id) => id,
            Err(err) => return report("id_ptr", err),
        };
        let enabled = match parse_enabled(enabled) {
            Ok(enabled) => enabled,
            Err(status) => return status,
        };
        with_world_mut(
            |world| match set_renderer_feature_enabled(world, kind, renderer, id_str, enabled) {
                Ok(()) => StatusCode::Ok,
                Err(err) => config_error_status(err),
            },
        )
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

/// Set one setting of a feature on the addressed renderer from a binary-value encoded `Value`.
///
/// # Safety
///
/// `renderer_id_ptr` is null or points to 16 readable bytes.
/// `id_ptr`, `key_ptr` and `value_ptr` reference their stated readable spans.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_renderer_set_feature_setting(
    kind: u32,
    renderer_id_ptr: *const u8,
    id_ptr: *const u8,
    id_len: i32,
    key_ptr: *const u8,
    key_len: i32,
    value_ptr: *const u8,
    value_len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let kind = match parse_kind(kind) {
            Ok(kind) => kind,
            Err(status) => return status,
        };
        // SAFETY: caller guarantees `renderer_id_ptr` is null or 16 readable bytes.
        let renderer = match unsafe { parse_renderer_id(renderer_id_ptr) } {
            Ok(renderer) => renderer,
            Err(status) => return status,
        };
        // SAFETY: caller guarantees readable UTF-8 span.
        let id_str = match unsafe { utf8(id_ptr, id_len) } {
            Ok(id) => id,
            Err(err) => return report("id_ptr", err),
        };
        // SAFETY: caller guarantees readable UTF-8 span.
        let key_str = match unsafe { utf8(key_ptr, key_len) } {
            Ok(key) => key,
            Err(err) => return report("key_ptr", err),
        };
        // SAFETY: caller guarantees readable byte span.
        let value_bytes = match unsafe { slice(value_ptr, value_len) } {
            Ok(bytes) => bytes,
            Err(err) => return report("value_ptr", err),
        };
        let value = match acacia_binary::binary_value::decode(value_bytes) {
            Ok(value) => value,
            Err(err) => {
                set_last_error(&format!("invalid binary setting value: {err}"));
                return StatusCode::InvalidArgument;
            }
        };
        with_world_mut(
            |world| match set_renderer_feature_setting(world, kind, renderer, id_str, key_str, value) {
                Ok(()) => StatusCode::Ok,
                Err(err) => config_error_status(err),
            },
        )
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

/// Construct and insert a registered render feature into the addressed renderer.
///
/// # Safety
///
/// `renderer_id_ptr` is null or points to 16 readable bytes.
/// `id_ptr`, `event_ptr` and `settings_ptr` reference their stated readable spans.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_renderer_insert_feature(
    kind: u32,
    renderer_id_ptr: *const u8,
    id_ptr: *const u8,
    id_len: i32,
    enabled: u8,
    event_ptr: *const u8,
    event_len: i32,
    has_order: u8,
    order: i32,
    settings_ptr: *const u8,
    settings_len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let kind = match parse_kind(kind) {
            Ok(kind) => kind,
            Err(status) => return status,
        };
        // SAFETY: caller guarantees `renderer_id_ptr` is null or 16 readable bytes.
        let renderer = match unsafe { parse_renderer_id(renderer_id_ptr) } {
            Ok(renderer) => renderer,
            Err(status) => return status,
        };
        // SAFETY: caller guarantees readable UTF-8 span.
        let id_str = match unsafe { utf8(id_ptr, id_len) } {
            Ok(id) => id,
            Err(err) => return report("id_ptr", err),
        };
        let enabled = match parse_enabled(enabled) {
            Ok(enabled) => enabled,
            Err(status) => return status,
        };
        // SAFETY: caller guarantees readable UTF-8 span.
        let event_str = match unsafe { utf8(event_ptr, event_len) } {
            Ok(event) => event,
            Err(err) => return report("event_ptr", err),
        };
        let event = match parse_event(event_str) {
            Ok(event) => event,
            Err(status) => return status,
        };
        let order = match has_order {
            0 => None,
            1 => Some(order),
            _ => {
                set_last_error("has_order must be 0 or 1");
                return StatusCode::InvalidArgument;
            }
        };
        // SAFETY: caller guarantees readable byte span.
        let settings_bytes = match unsafe { slice(settings_ptr, settings_len) } {
            Ok(bytes) => bytes,
            Err(err) => return report("settings_ptr", err),
        };
        let settings = if settings_bytes.is_empty() {
            Table::new()
        } else {
            let value = match acacia_binary::binary_value::decode(settings_bytes) {
                Ok(value) => value,
                Err(err) => {
                    set_last_error(&format!("invalid binary settings table: {err}"));
                    return StatusCode::InvalidArgument;
                }
            };
            match value {
                Value::Table(table) => table,
                _ => {
                    set_last_error("feature settings payload must be a table");
                    return StatusCode::InvalidArgument;
                }
            }
        };
        with_world_mut(|world| {
            match insert_renderer_feature(world, kind, renderer, id_str, enabled, event, order, &settings) {
                Ok(()) => StatusCode::Ok,
                Err(err) => config_error_status(err),
            }
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

/// Remove a render feature by ID from the addressed renderer.
///
/// # Safety
///
/// `renderer_id_ptr` is null or points to 16 readable bytes.
/// `id_ptr` points to `id_len` readable bytes, or `id_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_renderer_remove_feature(
    kind: u32,
    renderer_id_ptr: *const u8,
    id_ptr: *const u8,
    id_len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let kind = match parse_kind(kind) {
            Ok(kind) => kind,
            Err(status) => return status,
        };
        // SAFETY: caller guarantees `renderer_id_ptr` is null or 16 readable bytes.
        let renderer = match unsafe { parse_renderer_id(renderer_id_ptr) } {
            Ok(renderer) => renderer,
            Err(status) => return status,
        };
        // SAFETY: caller guarantees readable UTF-8 span.
        let id_str = match unsafe { utf8(id_ptr, id_len) } {
            Ok(id) => id,
            Err(err) => return report("id_ptr", err),
        };
        with_world_mut(|world| match remove_renderer_feature(world, kind, renderer, id_str) {
            Ok(()) => StatusCode::Ok,
            Err(err) => config_error_status(err),
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

/// Move a render feature within the addressed renderer by event name (empty keeps the current event) and order.
///
/// # Safety
///
/// `renderer_id_ptr` is null or points to 16 readable bytes.
/// `id_ptr` and `event_ptr` reference their stated readable spans.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_renderer_move_feature(
    kind: u32,
    renderer_id_ptr: *const u8,
    id_ptr: *const u8,
    id_len: i32,
    event_ptr: *const u8,
    event_len: i32,
    order: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let kind = match parse_kind(kind) {
            Ok(kind) => kind,
            Err(status) => return status,
        };
        // SAFETY: caller guarantees `renderer_id_ptr` is null or 16 readable bytes.
        let renderer = match unsafe { parse_renderer_id(renderer_id_ptr) } {
            Ok(renderer) => renderer,
            Err(status) => return status,
        };
        // SAFETY: caller guarantees readable UTF-8 span.
        let id_str = match unsafe { utf8(id_ptr, id_len) } {
            Ok(id) => id,
            Err(err) => return report("id_ptr", err),
        };
        // SAFETY: caller guarantees readable UTF-8 span.
        let event_str = match unsafe { utf8(event_ptr, event_len) } {
            Ok(event) => event,
            Err(err) => return report("event_ptr", err),
        };
        let event = match parse_event(event_str) {
            Ok(event) => event,
            Err(status) => return status,
        };
        with_world_mut(
            |world| match move_renderer_feature(world, kind, renderer, id_str, event, order) {
                Ok(()) => StatusCode::Ok,
                Err(err) => config_error_status(err),
            },
        )
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

/// Encode the native `SettingSchema` for a feature ID (or the kind's renderer
/// settings when `id_len` is 0) as a binary-value table.
///
/// # Safety
///
/// `renderer_id_ptr` is null or points to 16 readable bytes.
/// `id_ptr`, `out_ptr` and `required` reference their stated readable/writable spans.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_renderer_get_setting_info(
    kind: u32,
    renderer_id_ptr: *const u8,
    id_ptr: *const u8,
    id_len: i32,
    out_ptr: *mut u8,
    capacity: u32,
    required: Out<'_, u32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if required.is_null() {
            set_last_error("required length output is null");
            return StatusCode::InvalidArgument;
        }
        let kind = match parse_kind(kind) {
            Ok(kind) => kind,
            Err(status) => return status,
        };
        // SAFETY: caller guarantees `renderer_id_ptr` is null or 16 readable bytes.
        let renderer = match unsafe { parse_renderer_id(renderer_id_ptr) } {
            Ok(renderer) => renderer,
            Err(status) => return status,
        };
        // SAFETY: caller guarantees readable UTF-8 span.
        let id_str = match unsafe { utf8(id_ptr, id_len) } {
            Ok(id) => id,
            Err(err) => return report("id_ptr", err),
        };
        let capacity = match i32::try_from(capacity) {
            Ok(capacity) => capacity,
            Err(_) => {
                set_last_error("byte capacity is too large");
                return StatusCode::InvalidArgument;
            }
        };
        // SAFETY: caller guarantees `out_ptr` points to `capacity` writable bytes, or is null.
        let out = match unsafe { query_out_slice(out_ptr, capacity) } {
            Ok(out) => out,
            Err(err) => return report("out_ptr", err),
        };
        let feature_id = (!id_str.is_empty()).then_some(id_str);
        with_world(|world| {
            let schema = match renderer_setting_schema(world, kind, renderer, feature_id) {
                Ok(schema) => schema,
                Err(err) => return config_error_status(err),
            };
            let value = match acacia_binary::to_value(schema.as_ref()) {
                Ok(value) => value,
                Err(err) => {
                    set_last_error(&format!("failed to encode setting schema: {err}"));
                    return StatusCode::InternalError;
                }
            };
            let bytes = match acacia_binary::binary_value::encode(&value) {
                Ok(bytes) => bytes,
                Err(err) => {
                    set_last_error(&format!("failed to encode setting schema bytes: {err}"));
                    return StatusCode::InternalError;
                }
            };
            let Ok(needed) = u32::try_from(bytes.len()) else {
                set_last_error("encoded setting schema is too large");
                return StatusCode::InternalError;
            };
            required.write(needed);
            if out.len() < bytes.len() {
                set_last_error("insufficient setting schema output capacity");
                return StatusCode::InvalidArgument;
            }
            let _ = copy_exact(out, &bytes);
            StatusCode::Ok
        })
        .unwrap_or_else(|| {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        })
    })
}

#[cfg(test)]
#[path = "../tests/render_pipeline/features.rs"]
mod tests;
