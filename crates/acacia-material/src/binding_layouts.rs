use acacia_gpu::{GpuDevice, GpuError, api};

pub(crate) struct GeometryLayouts<T> {
    pub camera: T,
    pub scene: T,
    pub model: T,
    pub material: T,
}

impl<T: Copy> GeometryLayouts<T> {
    pub fn ordered(&self) -> [T; 4] {
        [self.camera, self.scene, self.model, self.material]
    }
}

impl GeometryLayouts<&api::BindGroupLayout> {
    pub fn create(&self, gpu: &GpuDevice, label: &str) -> Result<api::PipelineLayout, GpuError> {
        gpu.create_pipeline_layout(&api::PipelineLayoutDescriptor {
            label: Some(label),
            bind_group_layouts: &self.ordered().map(Some),
            immediate_size: 0,
        })
    }
}

pub(crate) fn instance_entries(gpu_driven: bool) -> Vec<acacia_rhi::BindGroupLayoutEntry> {
    (1..if gpu_driven { 3 } else { 2 })
        .map(|binding| acacia_rhi::BindGroupLayoutEntry {
            binding,
            visibility: acacia_rhi::ShaderStages::VERTEX,
            ty: acacia_rhi::BindingType::Buffer {
                ty: acacia_rhi::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        })
        .collect()
}

pub(crate) fn bindless_entries(capacity: u32) -> [acacia_rhi::BindGroupLayoutEntry; 3] {
    assert!(capacity >= 1, "capacity >= 1");
    [
        acacia_rhi::BindGroupLayoutEntry {
            binding: 0,
            visibility: acacia_rhi::ShaderStages::FRAGMENT,
            ty: acacia_rhi::BindingType::Texture {
                sample_type: acacia_rhi::TextureSampleType::Float { filterable: true },
                view_dimension: acacia_rhi::TextureViewDimension::D2,
                multisampled: false,
            },
            count: Some(capacity),
        },
        acacia_rhi::BindGroupLayoutEntry {
            binding: 1,
            visibility: acacia_rhi::ShaderStages::FRAGMENT,
            ty: acacia_rhi::BindingType::Sampler(acacia_rhi::SamplerBindingType::Filtering),
            count: None,
        },
        acacia_rhi::BindGroupLayoutEntry {
            binding: 2,
            visibility: acacia_rhi::ShaderStages::FRAGMENT,
            ty: acacia_rhi::BindingType::Buffer {
                ty: acacia_rhi::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        },
    ]
}
