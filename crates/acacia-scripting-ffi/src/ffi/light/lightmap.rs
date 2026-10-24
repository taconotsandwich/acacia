use acacia_scripting_core::error_buffer::set_last_error;

/// # Safety
/// When non-null, `out_ptr` must be writable for `out_len` bytes.
#[no_mangle]
pub unsafe extern "C" fn acacia_lightmap_data_bytes(
    handle: u64,
    out_ptr: *mut u8,
    out_len: i32,
) -> i32 {
    if out_len < 0 {
        return -1;
    }
    let Some(data) =
        acacia_scripting_core::assets::loaded_asset::<acacia_light3d::LightmapData>(handle)
    else {
        set_last_error("handle is not loaded lightmap data");
        return -1;
    };
    let bytes = data.encode();
    if !out_ptr.is_null() && out_len > 0 {
        unsafe {
            std::ptr::copy_nonoverlapping(
                bytes.as_ptr(),
                out_ptr,
                bytes.len().min(out_len as usize),
            );
        }
    }
    bytes.len() as i32
}

#[cfg(test)]
#[path = "../../tests/ffi/light/lightmap.rs"]
mod tests;
