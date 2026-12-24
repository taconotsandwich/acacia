use acacia_render::CameraRenderers;
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world, write_world_status};

/// Draw at the quality level at index `level`, or at the one automatic
/// selection picks for -1, from the start of the next frame.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_render_pipeline_set_quality_level(level: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let level = match level {
            -1 => None,
            level => match usize::try_from(level) {
                Ok(level) => Some(level),
                Err(_) => {
                    set_last_error("level must be a quality level index, or -1 to select it automatically");
                    return StatusCode::InvalidArgument;
                }
            },
        };
        let set = write_world_status(|world| {
            let Some(mut renderers) = world.get_resource_mut::<CameraRenderers>() else {
                set_last_error("the camera renderers are not assembled, so they have no quality levels");
                return Err(StatusCode::NotReady);
            };
            renderers.set_quality_level(level).map_err(|error| {
                set_last_error(&error.to_string());
                StatusCode::InvalidArgument
            })
        });
        set.map_or_else(|status| status, |()| StatusCode::Ok)
    })
}

/// The index of the quality level set for the cameras, or -1 while
/// automatic selection picks it or the cameras are not assembled.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_render_pipeline_get_quality_level() -> i32 {
    acacia_ffi_abi::guard(|| {
        read_world(|world| {
            world
                .get_resource::<CameraRenderers>()
                .and_then(|renderers| renderers.quality_level())
                .and_then(|level| i32::try_from(level).ok())
                .unwrap_or(-1)
        })
        .unwrap_or(-1)
    })
}

#[cfg(test)]
#[path = "../tests/render_pipeline/quality.rs"]
mod tests;
