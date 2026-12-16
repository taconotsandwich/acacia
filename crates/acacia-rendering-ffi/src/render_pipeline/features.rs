use std::mem::MaybeUninit;

use acacia_ffi_abi::{copy_exact, query_out_slice, utf8};
use acacia_render::AcaciaRenderPipeline;
use acacia_render::feature::AcaciaRenderPipelineFeatureInfo;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::{StatusCode, report};

/// Get the number of features in the render pipeline.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_render_pipeline_get_feature_count() -> i32 {
    acacia_ffi_abi::guard(|| {
        with_world(|world| world.resource::<AcaciaRenderPipeline>().feature_count() as i32).unwrap_or(0)
    })
}

/// Copy the text `text` picks from the feature at `index` whole into `out`:
/// the bytes written, the negated size when `out` is a size query or too
/// small, or 0 when `index` is out of range.
fn copy_feature_text(
    index: i32,
    out: &mut [MaybeUninit<u8>],
    text: fn(&AcaciaRenderPipelineFeatureInfo) -> &str,
) -> i32 {
    with_world(|world| {
        let info = world.resource::<AcaciaRenderPipeline>().feature_info();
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

/// Read the feature ID string at `index` into a caller-provided buffer.
///
/// Returns bytes written on success. If `out_buf` is null or `buf_len` is too
/// small, returns the negated required size. Returns 0 if `index` is out of range.
///
/// # Safety
///
/// `out_buf` points to `buf_len` writable bytes, or is null.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_render_pipeline_get_feature_id(index: i32, out_buf: *mut u8, buf_len: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `buf_len` writable bytes, or null to query the size.
        let out = match unsafe { query_out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                return 0;
            }
        };
        copy_feature_text(index, out, |info| info.id)
    })
}

/// Read the feature display name at `index` into a caller-provided buffer.
///
/// Same protocol as `acacia_render_pipeline_get_feature_id`.
///
/// # Safety
///
/// `out_buf` points to `buf_len` writable bytes, or is null.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_render_pipeline_get_feature_name(index: i32, out_buf: *mut u8, buf_len: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `out_buf` as `buf_len` writable bytes, or null to query the size.
        let out = match unsafe { query_out_slice(out_buf, buf_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_buf", err);
                return 0;
            }
        };
        copy_feature_text(index, out, |info| info.name.as_str())
    })
}

/// Get whether the feature at `index` is enabled (1) or disabled (0).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_render_pipeline_get_feature_enabled(index: i32) -> u8 {
    acacia_ffi_abi::guard(|| {
        with_world(|world| {
            let pipeline = world.resource::<AcaciaRenderPipeline>();
            let info = pipeline.feature_info();
            let idx = index as usize;
            if idx >= info.len() {
                return 0;
            }
            if info[idx].enabled { 1 } else { 0 }
        })
        .unwrap_or(0)
    })
}

/// Set a feature's enabled state by its stable ID string.
///
/// # Safety
///
/// `id_ptr` points to `id_len` readable bytes, or `id_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_render_pipeline_set_feature_enabled(
    id_ptr: *const u8,
    id_len: i32,
    enabled: u8,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `id_ptr` as `id_len` readable UTF-8 bytes.
        let id_str = match unsafe { utf8(id_ptr, id_len) } {
            Ok(id) => id,
            Err(err) => return report("id_ptr", err),
        };
        let enabled = match enabled {
            0 => false,
            1 => true,
            _ => {
                set_last_error("enabled must be 0 or 1");
                return StatusCode::InvalidArgument;
            }
        };
        match with_world_mut(|world| {
            let changed = world
                .resource_mut::<AcaciaRenderPipeline>()
                .set_feature_enabled(id_str, enabled);
            if changed {
                StatusCode::Ok
            } else {
                set_last_error(&format!("render feature \"{id_str}\" was not found"));
                StatusCode::InvalidArgument
            }
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

#[cfg(test)]
#[path = "../tests/render_pipeline/features.rs"]
mod tests;
