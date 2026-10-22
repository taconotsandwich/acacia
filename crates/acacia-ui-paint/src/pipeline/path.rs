use super::*;

pub struct UiPathPipelines {
    pub plain: acacia_gpu::api::RenderPipeline,
    pub depth: acacia_gpu::api::RenderPipeline,
    pub depth_always: acacia_gpu::api::RenderPipeline,
    pub stencil: acacia_gpu::api::RenderPipeline,
}

impl UiPathPipelines {
    pub(super) fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        view_layout: &acacia_gpu::api::BindGroupLayout,
        target: acacia_gpu::api::TextureFormat,
        depth: acacia_gpu::api::TextureFormat,
    ) -> Result<Self, ShaderError> {
        let package = fixed_package(shaders, "ui_path", target)?;
        let module = gpu.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
            label: Some("ui_path_shader"),
            package: &package,
        })?;
        let layout = gpu.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
            label: Some("ui_path_pipeline"),
            bind_group_layouts: &[Some(view_layout)],
            immediate_size: 0,
        })?;
        let create = |label, state| create_ui_pipeline(gpu, label, &layout, &module, target, state);
        Ok(Self {
            plain: create("ui_path", None)?,
            depth: create(
                "ui_path_depth",
                Some(depth_state(
                    depth,
                    acacia_gpu::api::CompareFunction::LessEqual,
                )),
            )?,
            depth_always: create(
                "ui_path_depth_always",
                Some(depth_state(depth, acacia_gpu::api::CompareFunction::Always)),
            )?,
            stencil: create("ui_path_stencil", Some(stencil::test_state()))?,
        })
    }
}
