use acacia_gpu::{GpuDevice, GpuError};

pub struct UiLayerPipelines {
    pub composite: acacia_gpu::api::RenderPipeline,
    pub composite_depth: acacia_gpu::api::RenderPipeline,
    pub composite_depth_always: acacia_gpu::api::RenderPipeline,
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
        depth_format: acacia_gpu::api::TextureFormat,
    ) -> Result<Self, GpuError> {
        let pipeline = |label, entries, blend, depth| {
            super::create_composite_pipeline(
                gpu, label, layout, module, entries, format, blend, depth,
            )
        };
        let over = Some(acacia_gpu::api::BlendState::PREMULTIPLIED_ALPHA_BLENDING);
        let test = Some(super::depth_state(
            depth_format,
            acacia_gpu::api::CompareFunction::LessEqual,
        ));
        let always = Some(super::depth_state(
            depth_format,
            acacia_gpu::api::CompareFunction::Always,
        ));
        Ok(Self {
            composite: pipeline("ui_composite", ("vs_main", "fs_main"), over, None)?,
            composite_depth: pipeline("ui_composite_depth", ("vs_main", "fs_main"), over, test)?,
            composite_depth_always: pipeline(
                "ui_composite_depth_always",
                ("vs_main", "fs_main"),
                over,
                always,
            )?,
            blur: pipeline("ui_layer_blur", ("vs_blur", "fs_blur"), None, None)?,
            filter: pipeline("ui_layer_filter", ("vs_filter", "fs_main"), None, None)?,
            shadow: pipeline("ui_layer_shadow", ("vs_filter", "fs_shadow"), None, None)?,
        })
    }
}
