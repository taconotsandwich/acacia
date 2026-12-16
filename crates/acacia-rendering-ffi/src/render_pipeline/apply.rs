use acacia_ffi_abi::slice;
use acacia_render::config::RenderFeatureConstructorRegistry;
use acacia_render::{AcaciaRenderPipeline, AcaciaRendererConfig};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;
use acacia_scripting_core::{StatusCode, report};

use super::builder::build_pipeline_from_config;
use super::hooks::prepare_pipeline_applies;

/// Replace the native render pipeline from a baked binary `AcaciaRendererConfig`.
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
        let config = match AcaciaRendererConfig::from_binary(config_bytes) {
            Ok(config) => config,
            Err(err) => {
                set_last_error(&format!("invalid binary render pipeline config: {err}"));
                return StatusCode::InvalidArgument;
            }
        };

        let status = with_world_mut(|world| {
            // Scope the registry borrow so the pipeline is fully built (it owns the
            // constructed features) before apply_built_pipeline takes &mut World.
            let built = {
                let Some(registry) = world.get_resource::<RenderFeatureConstructorRegistry>() else {
                    set_last_error(
                        "no RenderFeatureConstructorRegistry resource present; render packages \
                     populate it during their plugin build before a pipeline can be applied",
                    );
                    return StatusCode::InvalidArgument;
                };
                let previous = world
                    .get_resource::<AcaciaRenderPipeline>()
                    .map(|pipeline| pipeline.clone());
                match build_pipeline_from_config(&config, previous, |id, settings, context| {
                    registry
                        .construct(id, settings, context)
                        .map_err(|error| error.to_string())
                }) {
                    Ok(built) => built,
                    Err(err) => {
                        set_last_error(&err);
                        return StatusCode::InvalidArgument;
                    }
                }
            };
            let prepared = match prepare_pipeline_applies(&config) {
                Ok(prepared) => prepared,
                Err(err) => {
                    set_last_error(&err.to_string());
                    return StatusCode::InvalidArgument;
                }
            };
            for message in &built.dropped {
                tracing::error!("render pipeline config: {message}");
            }
            for apply in prepared {
                apply(world);
            }
            world.insert_resource(built.pipeline);
            StatusCode::Ok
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
