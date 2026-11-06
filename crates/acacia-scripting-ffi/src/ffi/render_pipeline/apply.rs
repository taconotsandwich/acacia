use acacia_render::config::RenderFeatureConstructorRegistry;
use acacia_render::{PipelineConfig, RenderPipeline};
use acacia_scripting_core::StatusCode;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::write_world as with_world_mut;

use super::builder::build_pipeline_from_config;
use super::replacement::apply_built_pipeline;

/// Replace the native render pipeline from a baked binary `PipelineConfig`.
///
/// # Safety
///
/// `config_ptr` must point to `config_len` bytes of binary-value data.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_render_pipeline_apply_config(
    config_ptr: *const u8,
    config_len: i32,
) -> StatusCode {
    if config_ptr.is_null() || config_len < 0 {
        set_last_error("invalid render pipeline config pointer or length");
        return StatusCode::InvalidArgument;
    }

    let config_bytes = unsafe { std::slice::from_raw_parts(config_ptr, config_len as usize) };
    let config = match PipelineConfig::from_binary(config_bytes) {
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
                .get_resource::<RenderPipeline>()
                .map(|pipeline| pipeline.clone());
            match build_pipeline_from_config(&config, previous, |id, settings, context| {
                registry.construct(id, settings, context)
            }) {
                Ok(built) => built,
                Err(err) => {
                    set_last_error(&err);
                    return StatusCode::InvalidArgument;
                }
            }
        };
        for message in &built.dropped {
            tracing::error!("render pipeline config: {message}");
        }
        #[cfg(feature = "acacia-rendering2d")]
        acacia_render2d::apply_sort_settings(world, &config);
        apply_built_pipeline(world, built)
    });

    match status {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
