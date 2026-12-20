use acacia_ffi_abi::slice;
use acacia_render::config::apply_authored_config;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{StatusCode, report};

/// Replace the native render pipeline from a baked binary `AcaciaRendererConfig`,
/// routed through `assemble_renderers`.
///
/// # Safety
///
/// `config_ptr` points to `config_len` readable bytes, or `config_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_render_pipeline_apply_config(config_ptr: *const u8, config_len: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `config_ptr` as `config_len` readable bytes.
        let config_bytes = match unsafe { slice(config_ptr, config_len) } {
            Ok(bytes) => bytes,
            Err(err) => return report("config_ptr", err),
        };
        let status = with_world_mut(|world| match apply_authored_config(world, config_bytes) {
            Ok(diagnostics) => {
                for diagnostic in diagnostics {
                    tracing::error!("render pipeline config: {diagnostic}");
                }
                StatusCode::Ok
            }
            Err(err) => {
                set_last_error(&err.to_string());
                StatusCode::InvalidArgument
            }
        });

        match status {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

#[cfg(test)]
#[path = "../tests/render_pipeline/apply.rs"]
mod tests;
