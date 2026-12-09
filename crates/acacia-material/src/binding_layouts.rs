use std::collections::BTreeSet;

use acacia_gpu::pipeline_cache::RenderPipelineRequest;
use acacia_gpu::{
    BindGroupStore, BufferStore, CachedBindGroupEntry, GpuBindGroupId, GpuBindGroupLayoutId, GpuBufferId, GpuDevice,
    GpuError, GpuSamplerId, GpuTextureId, SamplerCache, TextureStore, api,
};
use acacia_mesh::SurfaceVertex;
use acacia_shader::{ShaderError, ShaderLibrary};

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

pub(crate) fn fragment_uniform_entry(binding: u32) -> acacia_rhi::BindGroupLayoutEntry {
    acacia_rhi::BindGroupLayoutEntry {
        binding,
        visibility: acacia_rhi::ShaderStages::FRAGMENT,
        ty: acacia_rhi::BindingType::Buffer {
            ty: acacia_rhi::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

pub(crate) fn fragment_texture_entry(binding: u32) -> acacia_rhi::BindGroupLayoutEntry {
    acacia_rhi::BindGroupLayoutEntry {
        binding,
        visibility: acacia_rhi::ShaderStages::FRAGMENT,
        ty: acacia_rhi::BindingType::Texture {
            sample_type: acacia_rhi::TextureSampleType::Float { filterable: true },
            view_dimension: acacia_rhi::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

pub(crate) fn fragment_sampler_entry(binding: u32) -> acacia_rhi::BindGroupLayoutEntry {
    acacia_rhi::BindGroupLayoutEntry {
        binding,
        visibility: acacia_rhi::ShaderStages::FRAGMENT,
        ty: acacia_rhi::BindingType::Sampler(acacia_rhi::SamplerBindingType::Filtering),
        count: None,
    }
}

pub(crate) fn single_texture_material_layout(
    gpu: &GpuDevice,
    bind_groups: &mut BindGroupStore,
    label: &str,
) -> GpuBindGroupLayoutId {
    bind_groups.create_layout(
        gpu,
        &acacia_rhi::BindGroupLayoutDescriptor::new(vec![
            fragment_uniform_entry(0),
            fragment_texture_entry(1),
            fragment_sampler_entry(2),
        ])
        .with_label(label),
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn create_single_texture_material_bind_group(
    gpu: &GpuDevice,
    buffers: &mut BufferStore,
    bind_groups: &mut BindGroupStore,
    textures: &TextureStore,
    samplers: &SamplerCache,
    label: &str,
    layout: GpuBindGroupLayoutId,
    uniform_bytes: &[u8],
    texture_handle: GpuTextureId,
    sampler_handle: GpuSamplerId,
) -> (GpuBufferId, GpuBindGroupId) {
    let buffer = buffers.create_init(gpu, label, uniform_bytes, acacia_rhi::BufferUsages::UNIFORM);
    let bind_group = bind_groups
        .create_group(
            gpu,
            layout,
            &[
                CachedBindGroupEntry::Buffer {
                    binding: 0,
                    handle: buffer,
                },
                CachedBindGroupEntry::TextureView {
                    binding: 1,
                    handle: texture_handle,
                },
                CachedBindGroupEntry::Sampler {
                    binding: 2,
                    handle: sampler_handle,
                },
            ],
            buffers,
            textures,
            samplers,
        )
        .unwrap_or_else(|e| panic!("failed to create {label} bind group: {e}"));
    (buffer, bind_group)
}

pub(crate) struct SurfacePipelineDesc<'a> {
    pub label: &'a str,
    pub layout: &'a api::PipelineLayout,
    pub module: &'a api::ShaderModule,
    pub vertex_entry: &'a str,
    pub fragment_entry: &'a str,
    pub targets: &'a [Option<acacia_rhi::ColorTargetState>],
    pub depth_format: acacia_rhi::TextureFormat,
    pub depth_write_enabled: bool,
    pub depth_compare: acacia_core::CompareFunction,
    pub cull_mode: Option<acacia_rhi::Face>,
    pub sample_count: u32,
}

pub(crate) fn create_surface_pipeline(desc: SurfacePipelineDesc<'_>) -> Result<RenderPipelineRequest, GpuError> {
    let vertex_layout = SurfaceVertex::layout();
    RenderPipelineRequest::new(&api::RenderPipelineDescriptor {
        label: Some(desc.label),
        layout: Some(desc.layout),
        vertex: api::VertexState {
            module: desc.module,
            entry_point: Some(desc.vertex_entry),
            buffers: std::slice::from_ref(&vertex_layout),
            compilation_options: Default::default(),
        },
        fragment: Some(api::FragmentState {
            module: desc.module,
            entry_point: Some(desc.fragment_entry),
            targets: desc.targets,
            compilation_options: Default::default(),
        }),
        primitive: acacia_rhi::PrimitiveState {
            topology: acacia_rhi::PrimitiveTopology::TriangleList,
            front_face: acacia_core::FrontFace::Ccw,
            cull_mode: desc.cull_mode,
            ..Default::default()
        },
        depth_stencil: Some(acacia_rhi::DepthStencilState {
            format: desc.depth_format,
            depth_write_enabled: Some(desc.depth_write_enabled),
            depth_compare: Some(desc.depth_compare),
            stencil: acacia_rhi::StencilState::default(),
            bias: acacia_rhi::DepthBiasState::default(),
        }),
        multisample: acacia_rhi::MultisampleState {
            count: desc.sample_count,
            ..Default::default()
        },
        multiview_mask: None,
        cache: None,
    })
}

pub(crate) struct BindlessPipelineSpec<'a> {
    pub package_name: &'a str,
    pub shader_label: &'a str,
    pub bgl_label: &'a str,
    pub pipeline_layout_label: &'a str,
    pub pipeline_label: &'a str,
    pub camera_layout: &'a api::BindGroupLayout,
    pub scene_layout: &'a api::BindGroupLayout,
    pub gpu_driven_instance_bgl: &'a api::BindGroupLayout,
    pub hdr_format: acacia_rhi::TextureFormat,
    pub depth_format: acacia_rhi::TextureFormat,
    pub sample_count: u32,
}

pub(crate) fn build_bindless_pipeline(
    gpu: &GpuDevice,
    shaders: &ShaderLibrary,
    spec: BindlessPipelineSpec<'_>,
) -> Result<(Option<RenderPipelineRequest>, Option<api::BindGroupLayout>), ShaderError> {
    let bindless_features = acacia_rhi::GraphicsFeatures::TEXTURE_BINDING_ARRAY
        | acacia_rhi::GraphicsFeatures::SAMPLED_TEXTURE_STORAGE_BUFFER_NON_UNIFORM_INDEX
        | acacia_rhi::GraphicsFeatures::PARTIALLY_BOUND_BINDING_ARRAY;
    if !gpu.features().contains(bindless_features) {
        return Ok((None, None));
    }

    let mut bindless_defines = BTreeSet::new();
    bindless_defines.insert("GPU_DRIVEN_INSTANCING".to_string());
    bindless_defines.insert("BINDLESS".to_string());
    let bindless_package = crate::shader_package::variant(shaders, spec.package_name, bindless_defines)?;
    let bindless_shader_module = gpu.create_shader_module(&api::ShaderModuleDescriptor {
        label: Some(spec.shader_label),
        package: &bindless_package,
    })?;

    let bindless_textures_bgl = gpu.create_bind_group_layout(
        &acacia_rhi::BindGroupLayoutDescriptor::new(
            bindless_entries(crate::bindless::DEFAULT_BINDLESS_CAPACITY).to_vec(),
        )
        .with_label(spec.bgl_label),
    )?;

    let bindless_pipeline_layout = GeometryLayouts {
        camera: spec.camera_layout,
        scene: spec.scene_layout,
        model: spec.gpu_driven_instance_bgl,
        material: &bindless_textures_bgl,
    }
    .create(gpu, spec.pipeline_layout_label)?;

    let targets = [Some(acacia_rhi::ColorTargetState {
        format: spec.hdr_format,
        blend: None,
        write_mask: acacia_rhi::ColorWrites::ALL,
    })];
    let pipeline = create_surface_pipeline(SurfacePipelineDesc {
        label: spec.pipeline_label,
        layout: &bindless_pipeline_layout,
        module: &bindless_shader_module,
        vertex_entry: "vs_main",
        fragment_entry: "fs_main",
        targets: &targets,
        depth_format: spec.depth_format,
        depth_write_enabled: true,
        depth_compare: acacia_core::CompareFunction::Less,
        cull_mode: Some(acacia_rhi::Face::Back),
        sample_count: spec.sample_count,
    })?;

    Ok((Some(pipeline), Some(bindless_textures_bgl)))
}

/// The culled instance records (binding 1) and the `visible_indices` a
/// GPU-driven draw reads them through (binding 2), whose dynamic offset
/// selects a batch's segment where `first_instance` cannot; see
/// [`acacia_render3d::CulledDraws`].
pub(crate) fn gpu_driven_instance_entries() -> [acacia_rhi::BindGroupLayoutEntry; 2] {
    [1, 2].map(|binding| acacia_rhi::BindGroupLayoutEntry {
        binding,
        visibility: acacia_rhi::ShaderStages::VERTEX,
        ty: acacia_rhi::BindingType::Buffer {
            ty: acacia_rhi::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: binding == 2,
            min_binding_size: None,
        },
        count: None,
    })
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
        fragment_sampler_entry(1),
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

#[cfg(test)]
mod tests {
    use super::gpu_driven_instance_entries;

    #[test]
    fn gpu_driven_instance_entries_enable_dynamic_offset_only_on_visible_binding() {
        let entries = gpu_driven_instance_entries();
        assert_eq!(entries.len(), 2);
        assert_eq!(entries[0].binding, 1);
        assert!(matches!(
            entries[0].ty,
            acacia_rhi::BindingType::Buffer {
                has_dynamic_offset: false,
                ..
            }
        ));
        assert_eq!(entries[1].binding, 2);
        assert!(matches!(
            entries[1].ty,
            acacia_rhi::BindingType::Buffer {
                has_dynamic_offset: true,
                ..
            }
        ));
    }
}
