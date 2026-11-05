use acacia_scripting_core::error_buffer::set_last_error;

/// # Safety
/// `out_dimensions`, when non-null, holds 2 u32 values. `out_ptr`, when
/// non-null with positive `out_len`, holds that many non-overlapping u16 values.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_lightmap_data_values(
    handle: u64,
    out_dimensions: *mut u32,
    out_ptr: *mut u16,
    out_len: i32,
) -> i32 {
    if out_len < 0 {
        set_last_error("invalid lighting data output length");
        return -1;
    }
    let Some(data) =
        acacia_scripting_core::assets::loaded_asset::<acacia_light3d::LightmapData>(handle)
    else {
        set_last_error("handle is not loaded lightmap data");
        return -1;
    };
    let channels = data.rgba16_float();
    if !out_ptr.is_null() && out_len > 0 && (out_len as usize) < channels.len() {
        set_last_error("lighting data output is too small");
        return -1;
    }
    let dimensions = data.size();
    if !out_dimensions.is_null() {
        unsafe {
            std::ptr::copy_nonoverlapping(dimensions.as_ptr(), out_dimensions, dimensions.len());
        }
    }
    if !out_ptr.is_null() && out_len > 0 {
        unsafe {
            std::ptr::copy_nonoverlapping(channels.as_ptr(), out_ptr, channels.len());
        }
    }
    channels.len() as i32
}

#[cfg(test)]
#[path = "../../tests/ffi/light/lightmap.rs"]
mod tests;
