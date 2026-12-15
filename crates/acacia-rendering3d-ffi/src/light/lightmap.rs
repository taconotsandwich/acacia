use acacia_scripting_core::abi::{Out, copy_exact, query_out_slice};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::report;

/// # Safety
/// `out_ptr` is null for a size query, or points to `out_len` writable u16 slots.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_lightmap_data_values(
    handle: u64,
    out_dimensions: Out<'_, [u32; 2]>,
    out_ptr: *mut u16,
    out_len: i32,
) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: C# passes `out_ptr` as `out_len` writable u16 slots, or null to query the count.
        let out = match unsafe { query_out_slice(out_ptr, out_len) } {
            Ok(out) => out,
            Err(err) => {
                report("out_ptr", err);
                return -1;
            }
        };
        let Some(data) = acacia_scripting_core::assets::loaded_asset::<acacia_light3d::LightmapData>(handle) else {
            set_last_error("handle is not loaded lightmap data");
            return -1;
        };
        let channels = data.rgba16_float();
        if !out.is_empty() && out.len() < channels.len() {
            set_last_error("lighting data output is too small");
            return -1;
        }
        out_dimensions.write(data.size());
        copy_exact(out, channels).required as i32
    })
}

#[cfg(test)]
#[path = "../tests/light/lightmap.rs"]
mod tests;
