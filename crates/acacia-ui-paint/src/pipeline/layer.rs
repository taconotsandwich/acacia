use acacia_gpu::{GpuDevice, GpuError};

/// The passes a layer's effect chain runs over its own surface.
pub struct UiLayerPipelines {
    pub blur: acacia_gpu::api::RenderPipeline,
    pub filter: acacia_gpu::api::RenderPipeline,
    pub shadow: acacia_gpu::api::RenderPipeline,
}

impl UiLayerPipelines {
    pub(super) fn new(
        gpu: &GpuDevice,
        layout: &acacia_gpu::api::PipelineLayout,
        module: &acacia_gpu::api::ShaderModule,
        format: acacia_gpu::api::TextureFormat,
    ) -> Result<Self, GpuError> {
        let pipeline = |label, entries| {
            super::create_composite_pipeline(
                gpu, label, layout, module, entries, format, None, None,
            )
        };
        Ok(Self {
            blur: pipeline("ui_layer_blur", ("vs_blur", "fs_blur"))?,
            filter: pipeline("ui_layer_filter", ("vs_filter", "fs_main"))?,
            shadow: pipeline("ui_layer_shadow", ("vs_filter", "fs_shadow"))?,
        })
    }
}
