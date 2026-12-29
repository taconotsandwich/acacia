//! What the scene drew before the water: its colour and depth, copied for
//! the water shader to read while it draws into both.

use std::collections::BTreeSet;

use acacia_core::FilterMode;
use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, ComputePass, ComputePipeline,
    ComputePipelineDescriptor, PipelineCompilationOptions, PipelineLayoutDescriptor, Sampler, ShaderModuleDescriptor,
};
use acacia_gpu::{GpuDevice, GpuError, GpuTextureId};
use acacia_render::{RenderResources, VirtualResourceId};
use acacia_rhi::{
    AddressMode, BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingType, SamplerBindingType, SamplerDescriptor,
    ShaderStages, StorageTextureAccess, TextureFormat, TextureSampleType, TextureViewDimension,
};
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};

/// The copy of the scene colour the water reads.
pub(crate) const SCENE_COLOR: &str = "water_scene_color";
/// The copy of the scene depth the water reads.
pub(crate) const SCENE_DEPTH: &str = "water_scene_depth";
pub(crate) const SCENE_COLOR_FORMAT: TextureFormat = TextureFormat::Rgba16Float;
pub(crate) const SCENE_DEPTH_FORMAT: TextureFormat = TextureFormat::R32Float;
/// The pixels along each side of a copy workgroup, as in `water/scene.wgsl`.
const WORKGROUP: u32 = 8;

/// The copy pipeline and the layout the water shader reads the copies by.
pub(crate) struct ScenePipelines {
    copy_layout: BindGroupLayout,
    copy: ComputePipeline,
    /// The layout of the copies in the water shader, as its group 3.
    pub(crate) layout: BindGroupLayout,
    sampler: Sampler,
}

#[derive(Clone, Copy)]
pub(crate) struct CopyIds {
    pub(crate) scene: VirtualResourceId,
    pub(crate) depth: VirtualResourceId,
    pub(crate) color_copy: VirtualResourceId,
    pub(crate) depth_copy: VirtualResourceId,
}

#[derive(Clone, Copy)]
pub(crate) struct SceneIds {
    pub(crate) color: VirtualResourceId,
    pub(crate) depth: VirtualResourceId,
}

impl ScenePipelines {
    pub(crate) fn new(gpu: &GpuDevice, library: &ShaderLibrary) -> Result<Self, ShaderError> {
        let texture = |binding, visibility, sample_type| BindGroupLayoutEntry {
            binding,
            visibility,
            ty: BindingType::Texture {
                sample_type,
                view_dimension: TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let storage = |binding, format| BindGroupLayoutEntry {
            binding,
            visibility: ShaderStages::COMPUTE,
            ty: BindingType::StorageTexture {
                access: StorageTextureAccess::WriteOnly,
                format,
                view_dimension: TextureViewDimension::D2,
            },
            count: None,
        };
        let unfilterable = TextureSampleType::Float { filterable: false };
        let copy_layout = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![
                texture(0, ShaderStages::COMPUTE, unfilterable),
                texture(1, ShaderStages::COMPUTE, TextureSampleType::Depth),
                storage(2, SCENE_COLOR_FORMAT),
                storage(3, SCENE_DEPTH_FORMAT),
            ])
            .with_label("water scene copy"),
        )?;
        let package = library.package(&VariantKey::new("water_scene", BTreeSet::new()))?;
        let module = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("water/scene.wgsl"),
            package,
        })?;
        let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("water scene copy"),
            bind_group_layouts: &[Some(&copy_layout)],
            immediate_size: 0,
        })?;
        let copy = gpu.create_compute_pipeline(&ComputePipelineDescriptor {
            label: Some("water scene copy"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("copy"),
            compilation_options: PipelineCompilationOptions::default(),
            cache: None,
        })?;
        let layout = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![
                texture(0, ShaderStages::FRAGMENT, TextureSampleType::Float { filterable: true }),
                BindGroupLayoutEntry {
                    binding: 1,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Sampler(SamplerBindingType::Filtering),
                    count: None,
                },
                texture(2, ShaderStages::FRAGMENT, unfilterable),
            ])
            .with_label("water scene"),
        )?;
        let sampler = gpu.create_sampler(&SamplerDescriptor {
            label: Some("water scene".into()),
            address_mode_u: AddressMode::ClampToEdge,
            address_mode_v: AddressMode::ClampToEdge,
            address_mode_w: AddressMode::ClampToEdge,
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        })?;
        Ok(Self {
            copy_layout,
            copy,
            layout,
            sampler,
        })
    }

    /// Copy the scene colour and depth into the water's copies.
    pub(crate) fn copy(
        &self,
        pass: &mut ComputePass<'_>,
        resources: &RenderResources<'_>,
        ids: CopyIds,
    ) -> Result<(), GpuError> {
        let color_copy = texture(resources, ids.color_copy, SCENE_COLOR)?;
        let size = resources.textures.size(color_copy)?;
        let group = resources.gpu.create_bind_group(&BindGroupDescriptor {
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
            label: Some("water scene copy"),
            layout: &self.copy_layout,
            entries: &[
                view_entry(0, resources, texture(resources, ids.scene, "scene_color")?)?,
                view_entry(1, resources, texture(resources, ids.depth, "depth")?)?,
                view_entry(2, resources, color_copy)?,
                view_entry(3, resources, texture(resources, ids.depth_copy, SCENE_DEPTH)?)?,
            ],
        })?;
        pass.set_pipeline(&self.copy);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(size.width.div_ceil(WORKGROUP), size.height.div_ceil(WORKGROUP), 1);
        Ok(())
    }

    /// The copies bound for the water shader.
    pub(crate) fn bind(&self, resources: &RenderResources<'_>, ids: SceneIds) -> Result<BindGroup, GpuError> {
        resources.gpu.create_bind_group(&BindGroupDescriptor {
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
            label: Some("water scene"),
            layout: &self.layout,
            entries: &[
                view_entry(0, resources, texture(resources, ids.color, SCENE_COLOR)?)?,
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Sampler(&self.sampler),
                },
                view_entry(2, resources, texture(resources, ids.depth, SCENE_DEPTH)?)?,
            ],
        })
    }
}

/// The texture the frame holds for `id`.
fn texture(resources: &RenderResources<'_>, id: VirtualResourceId, label: &str) -> Result<GpuTextureId, GpuError> {
    resources
        .allocations
        .texture_handle(id)
        .ok_or_else(|| GpuError::Command(format!("the frame holds no {label} for the water")))
}

fn view_entry<'a>(
    binding: u32,
    resources: &'a RenderResources<'_>,
    handle: GpuTextureId,
) -> Result<BindGroupEntry<'a>, GpuError> {
    Ok(BindGroupEntry {
        binding,
        resource: BindingResource::TextureView(resources.textures.view(handle)?),
    })
}
