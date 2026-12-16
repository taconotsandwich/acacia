use acacia_render::AcaciaRendererConfig;
use acacia_rendering_ffi::render_pipeline::{PipelineApply, PipelinePrepareError};

pub(crate) fn prepare(config: &AcaciaRendererConfig) -> Result<PipelineApply, PipelinePrepareError> {
    let config = config.clone();
    Ok(Box::new(move |world| {
        acacia_render2d::apply_sort_settings(world, &config);
    }))
}
