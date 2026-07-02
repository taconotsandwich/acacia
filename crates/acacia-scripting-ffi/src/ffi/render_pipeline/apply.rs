use acacia_render::PipelineConfig;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::StatusCode;

use super::builder::build_pipeline_from_config;
use super::replacement::apply_built_pipeline;

/// Replace the native render pipeline from a TOML `PipelineConfig`.
///
/// # Safety
///
/// `config_ptr` must point to `config_len` bytes of valid UTF-8.
#[no_mangle]
pub unsafe extern "C" fn acacia_render_pipeline_apply_config(
    config_ptr: *const u8,
    config_len: i32,
) -> StatusCode {
    if config_ptr.is_null() || config_len < 0 {
        set_last_error("invalid render pipeline config pointer or length");
        return StatusCode::InvalidArgument;
    }

    let config_str = match std::str::from_utf8(unsafe {
        std::slice::from_raw_parts(config_ptr, config_len as usize)
    }) {
        Ok(s) => s,
        Err(_) => {
            set_last_error("render pipeline config is not valid UTF-8");
            return StatusCode::InvalidArgument;
        }
    };

    let config = match PipelineConfig::from_toml(config_str) {
        Ok(config) => config,
        Err(err) => {
            set_last_error(&format!("invalid render pipeline config: {err}"));
            return StatusCode::InvalidArgument;
        }
    };

    let built = match build_pipeline_from_config(&config) {
        Ok(built) => built,
        Err(err) => {
            set_last_error(&err);
            return StatusCode::InvalidArgument;
        }
    };

    match with_world_mut(|world| apply_built_pipeline(world, built)) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
