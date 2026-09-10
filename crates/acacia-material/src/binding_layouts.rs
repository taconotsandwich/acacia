use acacia_gpu::{api, GpuDevice, GpuError};

pub(crate) struct GeometryLayouts<T> {
    pub camera: T,
    pub scene: T,
    pub model: T,
    pub material: T,
    pub instances: T,
}

impl<T: Copy> GeometryLayouts<T> {
    pub fn ordered(&self) -> [T; 5] {
        [
            self.camera,
            self.scene,
            self.model,
            self.material,
            self.instances,
        ]
    }
}

impl GeometryLayouts<&api::BindGroupLayout> {
    pub fn create(
        &self,
        gpu: &GpuDevice,
        label: &str,
        extra: &[&api::BindGroupLayout],
    ) -> Result<api::PipelineLayout, GpuError> {
        let mut layouts = self.ordered().map(Some).to_vec();
        layouts.extend(extra.iter().copied().map(Some));
        gpu.create_pipeline_layout(&api::PipelineLayoutDescriptor {
            label: Some(label),
            bind_group_layouts: &layouts,
            immediate_size: 0,
        })
    }
}

pub(crate) fn instance_entries(gpu_driven: bool) -> Vec<api::BindGroupLayoutEntry> {
    (0..if gpu_driven { 2 } else { 1 })
        .map(|binding| api::BindGroupLayoutEntry {
            binding,
            visibility: api::ShaderStages::VERTEX,
            ty: api::BindingType::Buffer {
                ty: api::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        })
        .collect()
}

pub(crate) fn bindless_entries(capacity: u32) -> [api::BindGroupLayoutEntry; 3] {
    [
        api::BindGroupLayoutEntry {
            binding: 0,
            visibility: api::ShaderStages::FRAGMENT,
            ty: api::BindingType::Texture {
                sample_type: api::TextureSampleType::Float { filterable: true },
                view_dimension: api::TextureViewDimension::D2,
                multisampled: false,
            },
            count: Some(std::num::NonZeroU32::new(capacity).expect("capacity >= 1")),
        },
        api::BindGroupLayoutEntry {
            binding: 1,
            visibility: api::ShaderStages::FRAGMENT,
            ty: api::BindingType::Sampler(api::SamplerBindingType::Filtering),
            count: None,
        },
        api::BindGroupLayoutEntry {
            binding: 2,
            visibility: api::ShaderStages::FRAGMENT,
            ty: api::BindingType::Buffer {
                ty: api::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        },
    ]
}
