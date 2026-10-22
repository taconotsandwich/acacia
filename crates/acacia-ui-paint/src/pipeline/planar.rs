use std::collections::BTreeSet;

use acacia_gpu::{api, GpuDevice, GpuError};
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};

pub struct UiPlanarPipelines {
    pub layout: api::BindGroupLayout,
    plain: api::RenderPipeline,
    depth: api::RenderPipeline,
    depth_always: api::RenderPipeline,
    stencil: api::RenderPipeline,
}

/// The three planes, their sampler and the conversion they are read through.
pub(super) fn source_layout(gpu: &GpuDevice) -> Result<api::BindGroupLayout, GpuError> {
    let plane = |binding| api::BindGroupLayoutEntry {
        binding,
        visibility: api::ShaderStages::FRAGMENT,
        ty: api::BindingType::Texture {
            sample_type: api::TextureSampleType::Float { filterable: true },
            view_dimension: api::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    gpu.create_bind_group_layout(&api::BindGroupLayoutDescriptor {
        label: Some("ui_planar_source"),
        entries: &[
            plane(0),
            plane(1),
            plane(2),
            api::BindGroupLayoutEntry {
                binding: 3,
                visibility: api::ShaderStages::FRAGMENT,
                ty: api::BindingType::Sampler(api::SamplerBindingType::Filtering),
                count: None,
            },
            api::BindGroupLayoutEntry {
                binding: 4,
                visibility: api::ShaderStages::FRAGMENT,
                ty: api::BindingType::Buffer {
                    ty: api::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: api::BufferSize::new(160),
                },
                count: None,
            },
        ],
    })
}

impl UiPlanarPipelines {
    pub(super) fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        view: &api::BindGroupLayout,
        layout: api::BindGroupLayout,
        target: api::TextureFormat,
        depth: api::TextureFormat,
    ) -> Result<Self, ShaderError> {
        let pipeline_layout = gpu.create_pipeline_layout(&api::PipelineLayoutDescriptor {
            label: Some("ui_planar_image"),
            bind_group_layouts: &[Some(view), Some(&layout)],
            immediate_size: 0,
        })?;
        let mut defines = BTreeSet::from(["PLANAR_YUV".to_owned()]);
        if !target.is_srgb() {
            defines.insert("TARGET_NEEDS_SRGB_ENCODE".to_owned());
        }
        let package = shaders.package(&VariantKey::new("ui_image", defines))?;
        let module = gpu.create_shader_module(&api::ShaderModuleDescriptor {
            label: Some("ui_planar_image"),
            package,
        })?;
        let make = |label, state| {
            super::create_ui_pipeline(gpu, label, &pipeline_layout, &module, target, state)
        };
        Ok(Self {
            layout,
            plain: make("ui_planar_image", None)?,
            depth: make(
                "ui_planar_image_depth",
                Some(super::depth_state(depth, api::CompareFunction::LessEqual)),
            )?,
            depth_always: make(
                "ui_planar_image_depth_always",
                Some(super::depth_state(depth, api::CompareFunction::Always)),
            )?,
            stencil: make(
                "ui_planar_image_stencil",
                Some(super::stencil::test_state()),
            )?,
        })
    }

    pub fn select(
        &self,
        depth_test: bool,
        depth_attachment: bool,
        stencil: bool,
    ) -> &api::RenderPipeline {
        if stencil {
            &self.stencil
        } else if depth_test {
            &self.depth
        } else if depth_attachment {
            &self.depth_always
        } else {
            &self.plain
        }
    }
}
