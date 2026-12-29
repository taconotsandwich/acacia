use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use acacia_core::{AssetId, Entity, FilterMode};
use acacia_ecs::Resource;
use acacia_gpu::api::{
    BindGroup, BindGroupDescriptor, BindGroupEntry, BindGroupLayout, BindingResource, Buffer, BufferInitDescriptor,
    RenderPipeline, Sampler,
};
use acacia_gpu::{GpuDevice, GpuError, GpuTextureId, TextureStore};
use acacia_image::Texture;
use acacia_render2d::{RenderPassTarget2D, SpriteMaskInteraction};
use acacia_rhi::{
    AddressMode, BufferDataLayout, BufferDescriptor, BufferUsages, Extent3d, SamplerDescriptor, TextureDimension,
    TextureFormat, TextureUsages,
};
use acacia_shader::{ShaderLibrary, TargetPipelines};

use super::render_pipeline;

type Target = (TextureFormat, u32, bool, Option<TextureFormat>, SpriteMaskInteraction);

pub(super) struct ShapeRenderResources {
    pub view_layout: BindGroupLayout,
    pub shape_layout: BindGroupLayout,
    pub texture_layout: BindGroupLayout,
    pub repeat: Sampler,
    pub clamp: Sampler,
    pub neutral: GpuTextureId,
    pub shapes: HashMap<Entity, GpuShape>,
    pub images: HashMap<(AssetId, bool), (Arc<Texture>, GpuTextureId)>,
    pipelines: Mutex<TargetPipelines<Target, RenderPipeline>>,
}

impl Resource for ShapeRenderResources {}

impl ShapeRenderResources {
    pub fn release_textures(self, textures: &mut TextureStore) {
        for (_, handle) in self.images.into_values() {
            let _ = textures.release(handle);
        }
        let _ = textures.release(self.neutral);
    }

    pub fn new(gpu: &GpuDevice, textures: &mut TextureStore, view_layout: BindGroupLayout) -> Result<Self, GpuError> {
        let shape_layout = render_pipeline::shape_layout(gpu)?;
        let texture_layout = acacia_render2d::atlas_bind_group_layout(gpu)?;
        let sampler = |address_mode| {
            gpu.create_sampler(&SamplerDescriptor {
                label: Some("terrain2d.sampler".into()),
                address_mode_u: address_mode,
                address_mode_v: address_mode,
                mag_filter: FilterMode::Nearest,
                min_filter: FilterMode::Nearest,
                mipmap_filter: FilterMode::Nearest,
                ..Default::default()
            })
        };
        let neutral = textures.create(
            gpu,
            &acacia_rhi::TextureDescriptor::new(
                Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
                TextureDimension::D2,
                TextureFormat::Rgba8Unorm,
                TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            )
            .with_label("terrain2d.neutral_normal"),
        );
        textures.write(
            gpu,
            neutral,
            &[128, 128, 255, 255],
            BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        )?;
        Ok(Self {
            view_layout,
            shape_layout,
            texture_layout,
            repeat: sampler(AddressMode::Repeat)?,
            clamp: sampler(AddressMode::ClampToEdge)?,
            neutral,
            shapes: HashMap::new(),
            images: HashMap::new(),
            pipelines: Mutex::default(),
        })
    }

    pub fn pipeline(
        &self,
        gpu: &GpuDevice,
        shaders: &ShaderLibrary,
        target: RenderPassTarget2D,
    ) -> Option<RenderPipeline> {
        let mut pipelines = self.pipelines.lock().unwrap_or_else(|error| error.into_inner());
        pipelines.get_or_build(
            (
                target.color_format,
                target.sample_count,
                target.lit,
                target.stencil_format,
                target.mask_interaction,
            ),
            || {
                render_pipeline::pipeline(
                    gpu,
                    shaders,
                    &self.view_layout,
                    &self.shape_layout,
                    &self.texture_layout,
                    target,
                )
            },
            |error| tracing::error!(%error, "failed to build Terrain2D pipeline"),
        )
    }

    pub fn texture_binding(
        &self,
        gpu: &GpuDevice,
        textures: &TextureStore,
        texture: GpuTextureId,
        repeat: bool,
    ) -> Result<BindGroup, GpuError> {
        gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("terrain2d.texture"),
            layout: &self.texture_layout,
            lifetime: acacia_rhi::BindGroupLifetime::Persistent,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: BindingResource::TextureView(textures.view(texture)?),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::Sampler(if repeat { &self.repeat } else { &self.clamp }),
                },
            ],
        })
    }
}

pub(super) struct GpuShape {
    pub revision: u64,
    pub parts: Vec<GpuPart>,
}

pub(super) struct GpuPart {
    pub vertices: Buffer,
    pub indices: Buffer,
    pub index_count: u32,
    pub uniform: Buffer,
    pub uniform_bind_group: BindGroup,
    pub uniform_bytes: Vec<u8>,
    pub color: Option<BindGroup>,
    pub normal: Option<BindGroup>,
    pub color_handle: Option<GpuTextureId>,
    pub normal_handle: Option<GpuTextureId>,
}

impl GpuPart {
    pub fn new(
        gpu: &GpuDevice,
        resources: &ShapeRenderResources,
        vertices: &[super::ShapeVertex],
        indices: &[u32],
    ) -> Result<Self, GpuError> {
        let vertices: Vec<[f32; 8]> = vertices
            .iter()
            .map(|vertex| {
                [
                    vertex.position.x,
                    vertex.position.y,
                    vertex.uv.x,
                    vertex.uv.y,
                    vertex.tangent.x,
                    vertex.tangent.y,
                    vertex.bitangent.x,
                    vertex.bitangent.y,
                ]
            })
            .collect();
        let vertex_buffer = gpu.create_buffer_init(&BufferInitDescriptor {
            label: Some("terrain2d.vertices"),
            contents: bytemuck::cast_slice(&vertices),
            usage: BufferUsages::VERTEX,
        })?;
        let index_buffer = gpu.create_buffer_init(&BufferInitDescriptor {
            label: Some("terrain2d.indices"),
            contents: bytemuck::cast_slice(indices),
            usage: BufferUsages::INDEX,
        })?;
        let uniform = gpu.create_buffer(&BufferDescriptor::labeled(
            "terrain2d.uniform",
            112,
            BufferUsages::UNIFORM | BufferUsages::COPY_DST,
        ))?;
        let uniform_bind_group = gpu.create_bind_group(&BindGroupDescriptor {
            label: Some("terrain2d.shape"),
            layout: &resources.shape_layout,
            lifetime: acacia_rhi::BindGroupLifetime::Persistent,
            entries: &[BindGroupEntry {
                binding: 0,
                resource: uniform.as_entire_binding(),
            }],
        })?;
        Ok(Self {
            vertices: vertex_buffer,
            indices: index_buffer,
            index_count: indices.len() as u32,
            uniform,
            uniform_bind_group,
            uniform_bytes: Vec::new(),
            color: None,
            normal: None,
            color_handle: None,
            normal_handle: None,
        })
    }
}
