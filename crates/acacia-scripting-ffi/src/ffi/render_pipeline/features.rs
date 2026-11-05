use acacia_render::RenderPipeline;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::StatusCode;

/// Get the number of features in the render pipeline.
#[unsafe(no_mangle)]
pub extern "C" fn acacia_render_pipeline_get_feature_count() -> i32 {
    with_world(|world| world.resource::<RenderPipeline>().feature_count() as i32).unwrap_or(0)
}

/// Read the feature ID string at `index` into a caller-provided buffer.
///
/// Returns bytes written on success. If `out_buf` is null or `buf_len` is too
/// small, returns the negated required size. Returns 0 if `index` is out of range.
///
/// # Safety
///
/// `out_buf` must point to at least `buf_len` writable bytes, or be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_render_pipeline_get_feature_id(
    index: i32,
    out_buf: *mut u8,
    buf_len: i32,
) -> i32 {
    with_world(|world| {
        let pipeline = world.resource::<RenderPipeline>();
        let info = pipeline.feature_info();
        let idx = index as usize;
        if idx >= info.len() {
            return 0;
        }
        let bytes = info[idx].id.as_bytes();
        if out_buf.is_null() || (buf_len as usize) < bytes.len() {
            return -(bytes.len() as i32);
        }
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, bytes.len());
        }
        bytes.len() as i32
    })
    .unwrap_or(0)
}

/// Read the feature display name at `index` into a caller-provided buffer.
///
/// Same protocol as `acacia_render_pipeline_get_feature_id`.
///
/// # Safety
///
/// `out_buf` must point to at least `buf_len` writable bytes, or be null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_render_pipeline_get_feature_name(
    index: i32,
    out_buf: *mut u8,
    buf_len: i32,
) -> i32 {
    with_world(|world| {
        let pipeline = world.resource::<RenderPipeline>();
        let info = pipeline.feature_info();
        let idx = index as usize;
        if idx >= info.len() {
            return 0;
        }
        let bytes = info[idx].name.as_bytes();
        if out_buf.is_null() || (buf_len as usize) < bytes.len() {
            return -(bytes.len() as i32);
        }
        unsafe {
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, bytes.len());
        }
        bytes.len() as i32
    })
    .unwrap_or(0)
}

/// Get whether the feature at `index` is enabled (1) or disabled (0).
#[unsafe(no_mangle)]
pub extern "C" fn acacia_render_pipeline_get_feature_enabled(index: i32) -> u8 {
    with_world(|world| {
        let pipeline = world.resource::<RenderPipeline>();
        let info = pipeline.feature_info();
        let idx = index as usize;
        if idx >= info.len() {
            return 0;
        }
        if info[idx].enabled {
            1
        } else {
            0
        }
    })
    .unwrap_or(0)
}

/// Set a feature's enabled state by its stable ID string.
///
/// # Safety
///
/// `id_ptr` must point to `id_len` bytes of valid UTF-8.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_render_pipeline_set_feature_enabled(
    id_ptr: *const u8,
    id_len: i32,
    enabled: u8,
) -> StatusCode {
    if id_ptr.is_null() || id_len < 0 {
        set_last_error("invalid id pointer or length");
        return StatusCode::InvalidArgument;
    }
    let enabled = match enabled {
        0 => false,
        1 => true,
        _ => {
            set_last_error("enabled must be 0 or 1");
            return StatusCode::InvalidArgument;
        }
    };
    let id_str =
        match std::str::from_utf8(unsafe { std::slice::from_raw_parts(id_ptr, id_len as usize) }) {
            Ok(s) => s,
            Err(_) => {
                set_last_error("id is not valid UTF-8");
                return StatusCode::InvalidArgument;
            }
        };
    match with_world_mut(|world| {
        let changed = world
            .resource_mut::<RenderPipeline>()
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
}
