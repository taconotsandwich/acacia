//! The physical sky drawn behind each view's scene: the view's sky-view
//! table in each direction and the discs of the atmosphere lights.

use std::collections::BTreeSet;

use acacia_core::{CompareFunction, FilterMode};
use acacia_ecs::World;
use acacia_gpu::api::{
    BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, FragmentState, PipelineLayoutDescriptor,
    RenderPass, RenderPipeline, RenderPipelineDescriptor, Sampler, ShaderModuleDescriptor, VertexState,
};
use acacia_gpu::{GpuDevice, GpuError};
use acacia_material::{CameraUniformBuffer, PipelineTarget};
use acacia_render::{RenderResources, RenderTargetSettings, VirtualResourceId};
use acacia_rhi::{
    AddressMode, BindGroupLayoutDescriptor, ColorTargetState, ColorWrites, DepthBiasState, DepthStencilState,
    MultisampleState, PrimitiveState, PrimitiveTopology, SamplerDescriptor, StencilState, TextureFormat,
};
use acacia_shader::{ShaderError, ShaderLibrary, VariantKey};

use super::SKY_VIEW_LUT;
use super::gpu::{LutGpu, sampler_entry, table_entry, uniform_entry};

/// The physical sky's pipeline, built for one set of render targets.
pub(crate) struct SkyGpu {
    target: PipelineTarget,
    pipeline: RenderPipeline,
    layout: BindGroupLayout,
    sampler: Sampler,
}

impl SkyGpu {
    /// The pipeline reading the camera by `camera`, drawing into the targets
    /// of `settings`.
    pub(crate) fn new(
        gpu: &GpuDevice,
        library: &ShaderLibrary,
        camera: &BindGroupLayout,
        settings: &RenderTargetSettings,
    ) -> Result<Self, ShaderError> {
        let layout = gpu.create_bind_group_layout(
            &BindGroupLayoutDescriptor::new(vec![
                uniform_entry(0),
                uniform_entry(1),
                table_entry(2),
                table_entry(3),
                sampler_entry(4),
            ])
            .with_label("physical sky"),
        )?;
        // The sky-view table's longitude wraps around u.
        let sampler = gpu.create_sampler(&SamplerDescriptor {
            label: Some("physical sky".into()),
            address_mode_u: AddressMode::Repeat,
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            ..Default::default()
        })?;
        let package = library.package(&VariantKey::new("physical_sky", BTreeSet::new()))?;
        let module = gpu.create_shader_module(&ShaderModuleDescriptor {
            label: Some("physical_sky"),
            package,
        })?;
        let pipeline_layout = gpu.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("physical sky"),
            bind_group_layouts: &[Some(camera), Some(&layout)],
            immediate_size: 0,
        })?;
        let pipeline = gpu.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("physical sky"),
            layout: Some(&pipeline_layout),
            vertex: VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                targets: &[Some(ColorTargetState {
                    format: settings.hdr_format,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: PrimitiveState {
                topology: PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: Some(sky_depth_stencil(settings.depth_format)),
            multisample: MultisampleState {
                count: settings.sample_count(),
                ..Default::default()
            },
            multiview_mask: None,
            cache: None,
        })?;
        Ok(Self {
            target: PipelineTarget::of(settings),
            pipeline,
            layout,
            sampler,
        })
    }

    /// Whether the pipeline draws into the targets of `settings`.
    pub(crate) fn draws_into(&self, settings: &RenderTargetSettings) -> bool {
        self.target == PipelineTarget::of(settings)
    }

    /// Draw the sky of the view `world`'s camera uniforms describe from
    /// `lut`'s tables and the sky-view table the view's graph holds.
    pub(crate) fn draw(
        &self,
        pass: &mut RenderPass<'_>,
        world: &World,
        lut: &LutGpu,
        resources: &RenderResources<'_>,
        sky_view_id: VirtualResourceId,
    ) -> Result<(), GpuError> {
        let camera = world
            .get_resource::<CameraUniformBuffer>()
            .ok_or_else(|| GpuError::Command("the sky has no camera to read".into()))?
            .bind_group;
        let camera = resources.bind_groups.get_group(camera)?;
        let sky_view = resources
            .allocations
            .texture_handle(sky_view_id)
            .ok_or_else(|| GpuError::Command(format!("the view holds no {SKY_VIEW_LUT}")))?;
        let group = resources.gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("physical sky"),
            layout: &self.layout,
            lifetime: acacia_rhi::BindGroupLifetime::Transient,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: lut.params.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: lut.view.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::TextureView(resources.textures.view(lut.transmittance)?),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: BindingResource::TextureView(resources.textures.view(sky_view)?),
                },
                BindGroupEntry {
                    binding: 4,
                    resource: BindingResource::Sampler(&self.sampler),
                },
            ],
        })?;
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, camera, &[]);
        pass.set_bind_group(1, &group, &[]);
        pass.draw(0..3, 0..1);
        Ok(())
    }
}

/// The sky lies on the far plane: it shows only where the scene left the
/// depth clear, and writes none.
fn sky_depth_stencil(format: TextureFormat) -> DepthStencilState {
    DepthStencilState {
        format,
        depth_write_enabled: Some(false),
        depth_compare: Some(CompareFunction::LessEqual),
        stencil: StencilState::default(),
        bias: DepthBiasState::default(),
    }
}
