use acacia_render::PipelineConfig;
use acacia_rendering_ffi::render_pipeline::PipelineApply;

pub(crate) fn prepare(config: &PipelineConfig) -> Result<PipelineApply, String> {
    let config = config.clone();
    Ok(Box::new(move |world| {
        acacia_render2d::apply_sort_settings(world, &config);
    }))
}
