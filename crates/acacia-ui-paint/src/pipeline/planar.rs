use acacia_gpu::{GpuDevice, GpuError, api};
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};
use std::collections::BTreeSet;

pub struct UIYuvPipelines {
    pub layout: api::BindGroupLayout,
    plain: api::RenderPipeline,
    depth: api::RenderPipeline,
    depth_always: api::RenderPipeline,
    stencil: api::RenderPipeline,
}

pub(super) fn yuv_source_layout_entries(plane_count: u32) -> Vec<acacia_rhi::BindGroupLayoutEntry> {
    let mut entries: Vec<_> = (0..plane_count)
        .map(|binding| acacia_rhi::BindGroupLayoutEntry {
            binding,
            visibility: acacia_rhi::ShaderStages::FRAGMENT,
            ty: acacia_rhi::BindingType::Texture {
                sample_type: acacia_rhi::TextureSampleType::Float { filterable: true },
                view_dimension: acacia_rhi::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        })
        .collect();
    entries.push(acacia_rhi::BindGroupLayoutEntry {
        binding: plane_count,
        visibility: acacia_rhi::ShaderStages::FRAGMENT,
        ty: acacia_rhi::BindingType::Sampler(acacia_rhi::SamplerBindingType::Filtering),
        count: None,
    });
    entries.push(acacia_rhi::BindGroupLayoutEntry {
        binding: plane_count + 1,
        visibility: acacia_rhi::ShaderStages::FRAGMENT,
        ty: acacia_rhi::BindingType::Buffer {
            ty: acacia_rhi::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: Some(160),
        },
        count: None,
    });
    entries
}

/// Bind group layout for YUV plane textures (`plane_count` of 2 for NV12 or 3
/// for planar YUV420), their filtering sampler, and the color uniform buffer.
pub(super) fn source_layout(
    gpu: &GpuDevice,
    label: &'static str,
    plane_count: u32,
) -> Result<api::BindGroupLayout, GpuError> {
    let entries = yuv_source_layout_entries(plane_count);
    gpu.create_bind_group_layout(&acacia_rhi::BindGroupLayoutDescriptor::new(entries).with_label(label))
}

pub(super) struct UIYuvPipelineInputs {
    pub layout: api::BindGroupLayout,
    pub variant_define: &'static str,
    pub labels: [&'static str; 4],
}

impl UIYuvPipelines {
    pub(super) fn new(
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        view: &api::BindGroupLayout,
        target: acacia_rhi::TextureFormat,
        depth: acacia_rhi::TextureFormat,
        inputs: UIYuvPipelineInputs,
    ) -> Result<Self, ShaderError> {
        let UIYuvPipelineInputs {
            layout,
            variant_define,
            labels,
        } = inputs;
        let [plain_label, depth_label, depth_always_label, stencil_label] = labels;
        let pipeline_layout = gpu.create_pipeline_layout(&api::PipelineLayoutDescriptor {
            label: Some(plain_label),
            bind_group_layouts: &[Some(view), Some(&layout)],
            immediate_size: 0,
        })?;
        let mut defines = BTreeSet::from([variant_define.to_owned()]);
        if !target.is_srgb() {
            defines.insert("TARGET_NEEDS_SRGB_ENCODE".to_owned());
        }
        let package = shaders.package(&VariantKey::new("ui_image", defines))?;
        let module = gpu.create_shader_module(&api::ShaderModuleDescriptor {
            label: Some(plain_label),
            package,
        })?;
        let make = |label, state| super::create_ui_pipeline(gpu, label, &pipeline_layout, &module, target, state);
        Ok(Self {
            layout,
            plain: make(plain_label, None)?,
            depth: make(
                depth_label,
                Some(super::depth_state(depth, acacia_core::CompareFunction::LessEqual)),
            )?,
            depth_always: make(
                depth_always_label,
                Some(super::depth_state(depth, acacia_core::CompareFunction::Always)),
            )?,
            stencil: make(stencil_label, Some(super::stencil::test_state()))?,
        })
    }

    pub fn select(&self, depth_test: bool, depth_attachment: bool, stencil: bool) -> &api::RenderPipeline {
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

#[cfg(test)]
#[path = "../tests/pipeline/planar/mod.rs"]
mod tests;
