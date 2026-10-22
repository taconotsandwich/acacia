use std::collections::{BTreeMap, BTreeSet};

use acacia_ecs::{Active, Entity, GlobalTransform3D, RenderLayers, World};
use acacia_gpu::StreamedBuffers;
use acacia_render::feature::{PipelineSlot, RenderFeature, RenderingPath, RenderingPaths};
use acacia_render::graph::RenderGraph;
use acacia_render::{CurrentRenderCamera, RenderTargetSettings};
use acacia_render3d::{Camera3D, Decal, DecalChannels, MaterialId};
use glam::{Mat4, Vec3};

use crate::camera_uniforms::CameraUniformBuffer;
use crate::material::{AlphaMode, MaterialStore};
use crate::pbr::PbrMaterial;
use crate::unlit::UnlitMaterial;

const DECAL_VERTEX_COUNT: u32 = 36;
const MIN_DECAL_SCALE: f32 = 1.0e-5;

/// Deferred decals projected onto the GBuffer.
///
/// Decals read the copied depth texture, reconstruct the shaded surface's world
/// position, clip that position against the decal entity's oriented box, and
/// write the selected GBuffer channels.
pub struct DecalFeature {
    /// The uniforms of each decal, in the order the decals draw.
    uniforms: StreamedBuffers,
}

impl DecalFeature {
    pub fn new() -> Self {
        Self {
            uniforms: StreamedBuffers::new("decal_uniform", acacia_gpu::api::BufferUsages::UNIFORM),
        }
    }
}

impl Default for DecalFeature {
    fn default() -> Self {
        Self::new()
    }
}

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
struct DecalUniforms {
    world_to_decal: [[f32; 4]; 4],
    decal_to_world: [[f32; 4]; 4],
    base_color: [f32; 4],
    projection_normal: [f32; 4],
    material: [f32; 4],
}

#[derive(Clone, Copy, Debug)]
struct DecalMaterialParams {
    base_color: [f32; 4],
    metallic: f32,
    roughness: f32,
    alpha_cutoff: f32,
}

impl Default for DecalMaterialParams {
    fn default() -> Self {
        Self {
            base_color: [1.0, 1.0, 1.0, 1.0],
            metallic: 0.0,
            roughness: 0.5,
            alpha_cutoff: 0.0,
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct DecalRenderItem {
    entity_index: u32,
    priority: i32,
    channel_bits: u8,
    uniforms: DecalUniforms,
}

struct PreparedDecal {
    channel_bits: u8,
    _uniform_buffer: acacia_gpu::api::Buffer,
    bind_group: acacia_gpu::api::BindGroup,
}

impl RenderFeature for DecalFeature {
    fn id(&self) -> &'static str {
        "acacia::decals"
    }

    // Decals draw into the G-buffer, which only the deferred path writes.
    fn rendering_paths(&self) -> RenderingPaths {
        RenderingPaths::only(RenderingPath::Deferred)
    }

    fn name(&self) -> &str {
        "Deferred Decals"
    }

    fn description(&self) -> &str {
        "Projects decals onto deferred GBuffer attachments"
    }

    fn requires(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("depth_linear".into()),
            PipelineSlot::Color("albedo".into()),
            PipelineSlot::Color("normal".into()),
            PipelineSlot::Color("metallic_roughness".into()),
        ]
    }

    fn produces(&self) -> Vec<PipelineSlot> {
        vec![
            PipelineSlot::Color("albedo".into()),
            PipelineSlot::Color("normal".into()),
            PipelineSlot::Color("metallic_roughness".into()),
        ]
    }

    fn build(&self, graph: &mut RenderGraph, world: &World) {
        let sample_count = world
            .get_resource::<RenderTargetSettings>()
            .map(|settings| *settings)
            .unwrap_or_default()
            .sample_count;
        let shader_package = world
            .get_resource::<acacia_shader::ShaderVariantCache>()
            .and_then(|cache| crate::shader_package::fixed(cache.library(), "decal").ok());
        let uniforms = self.uniforms.clone();

        graph.add_pass("decals", |b| {
            b.read("depth_linear");
            b.write_color("albedo", acacia_gpu::api::TextureFormat::Rgba8Unorm);
            b.write_color("normal", acacia_gpu::api::TextureFormat::Rgba16Float);
            b.write_color(
                "metallic_roughness",
                acacia_gpu::api::TextureFormat::Rg8Unorm,
            );

            b.set_execute_with_world(move |ctx, world, res| {
                let decals = collect_decal_render_items(world);
                if decals.is_empty() {
                    return;
                }

                let Some(camera_ub) = world.get_resource::<CameraUniformBuffer>() else {
                    tracing::warn!("decals: CameraUniformBuffer missing");
                    return;
                };
                let Ok(camera_bg) = res.bind_groups.get_group(camera_ub.bind_group) else {
                    tracing::warn!("decals: camera bind group lookup failed");
                    return;
                };
                let Ok(camera_layout) = res.bind_groups.get_layout(camera_ub.layout) else {
                    tracing::warn!("decals: camera bind group layout lookup failed");
                    return;
                };

                let Some(&depth_id) = res.resource_names.get("depth_linear") else {
                    tracing::warn!("decals: depth_linear resource not found");
                    return;
                };
                let Some(depth_handle) = res.allocations.texture_handle(depth_id) else {
                    tracing::warn!("decals: depth_linear texture handle missing");
                    return;
                };
                let Ok(depth_view) = res.textures.view(depth_handle) else {
                    tracing::warn!("decals: depth_linear texture view failed");
                    return;
                };

                let device = res.gpu;
                let Some(shader_package) = shader_package.as_ref() else {
                    tracing::warn!("decals: baked shader package missing");
                    return;
                };
                let Ok(depth_layout) = create_depth_bind_group_layout(device) else {
                    tracing::warn!("decals: depth layout creation failed");
                    return;
                };
                let Ok(decal_layout) = create_decal_bind_group_layout(device) else {
                    tracing::warn!("decals: uniform layout creation failed");
                    return;
                };
                let Ok(shader_module) =
                    device.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
                        label: Some("decal_projection_shader"),
                        package: shader_package,
                    })
                else {
                    tracing::warn!("decals: shader package creation failed");
                    return;
                };

                let Ok(depth_bg) =
                    device.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                        label: Some("decal_depth"),
                        layout: &depth_layout,
                        entries: &[acacia_gpu::api::BindGroupEntry {
                            binding: 0,
                            resource: acacia_gpu::api::BindingResource::TextureView(depth_view),
                        }],
                    })
                else {
                    tracing::warn!("decals: depth bind group creation failed");
                    return;
                };

                let mut pipelines = BTreeMap::new();
                for &bits in decals
                    .iter()
                    .map(|item| item.channel_bits)
                    .collect::<BTreeSet<_>>()
                    .iter()
                {
                    let Ok(pipeline) = create_decal_pipeline(
                        device,
                        &shader_module,
                        camera_layout,
                        &depth_layout,
                        &decal_layout,
                        sample_count,
                        DecalChannels::from_bits(bits),
                    ) else {
                        tracing::warn!("decals: pipeline creation failed");
                        return;
                    };
                    pipelines.insert(bits, pipeline);
                }

                let mut prepared = Vec::with_capacity(decals.len());
                for (index, item) in decals.iter().enumerate() {
                    let bytes = bytemuck::bytes_of(&item.uniforms);
                    let written = uniforms.get(index).write(device, bytes, |buffer, bytes| {
                        ctx.write_buffer(buffer, 0, bytes);
                    });
                    let Ok(uniform_buffer) = written else {
                        tracing::warn!("decals: uniform buffer creation failed");
                        return;
                    };
                    let Ok(bind_group) =
                        device.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                            label: Some("decal_uniforms"),
                            layout: &decal_layout,
                            entries: &[acacia_gpu::api::BindGroupEntry {
                                binding: 0,
                                resource: uniform_buffer.as_entire_binding(),
                            }],
                        })
                    else {
                        tracing::warn!("decals: uniform bind group creation failed");
                        return;
                    };
                    prepared.push(PreparedDecal {
                        channel_bits: item.channel_bits,
                        _uniform_buffer: uniform_buffer,
                        bind_group,
                    });
                }

                let pass = ctx.pass();
                pass.set_bind_group(0, camera_bg, &[]);
                pass.set_bind_group(1, &depth_bg, &[]);

                for decal in &prepared {
                    let Some(pipeline) = pipelines.get(&decal.channel_bits) else {
                        continue;
                    };
                    pass.set_pipeline(pipeline);
                    pass.set_bind_group(2, &decal.bind_group, &[]);
                    pass.draw(0..DECAL_VERTEX_COUNT, 0..1);
                }
            });
        });
    }
}

fn collect_decal_render_items(world: &World) -> Vec<DecalRenderItem> {
    let mut items = Vec::new();
    let camera_culling_mask = world
        .get_resource::<CurrentRenderCamera>()
        .and_then(|current| current.entity)
        .and_then(|entity| world.query_one::<&Camera3D, Active, ()>(entity))
        .map(|camera| camera.get().culling_mask)
        .unwrap_or(u32::MAX);

    world.query_each::<(Entity, &Decal, Option<&RenderLayers>, &GlobalTransform3D), Active, ()>(
        |(entity, decal, layers, transform)| {
            if decal.layer_mask == 0 {
                return;
            }
            let entity_layers = layers.copied().unwrap_or_default();
            if !entity_layers.intersects(decal.layer_mask)
                || !entity_layers.intersects(camera_culling_mask)
            {
                return;
            }
            let channel_bits = decal.channels.bits();
            if channel_bits == DecalChannels::NONE.bits() {
                return;
            }
            let Some(uniforms) = decal_uniforms(world, decal, transform) else {
                return;
            };

            items.push(DecalRenderItem {
                entity_index: entity.index(),
                priority: decal.priority,
                channel_bits,
                uniforms,
            });
        },
    );

    items.sort_by_key(|item| (item.priority, item.entity_index));
    items
}

fn decal_uniforms(
    world: &World,
    decal: &Decal,
    transform: &GlobalTransform3D,
) -> Option<DecalUniforms> {
    if !transform.scale.x.is_finite()
        || !transform.scale.y.is_finite()
        || !transform.scale.z.is_finite()
        || transform.scale.x.abs() <= MIN_DECAL_SCALE
        || transform.scale.y.abs() <= MIN_DECAL_SCALE
        || transform.scale.z.abs() <= MIN_DECAL_SCALE
    {
        return None;
    }

    let decal_to_world = Mat4::from_scale_rotation_translation(
        transform.scale,
        transform.rotation,
        transform.position,
    );
    let world_to_decal = decal_to_world.inverse();
    if !world_to_decal
        .to_cols_array()
        .iter()
        .all(|value| value.is_finite())
    {
        return None;
    }

    let material = decal_material_params(world, decal);
    let projection_normal = (transform.rotation * Vec3::Y).normalize_or_zero();

    Some(DecalUniforms {
        world_to_decal: world_to_decal.to_cols_array_2d(),
        decal_to_world: decal_to_world.to_cols_array_2d(),
        base_color: material.base_color,
        projection_normal: [
            projection_normal.x,
            projection_normal.y,
            projection_normal.z,
            material.base_color[3],
        ],
        material: [
            material.metallic.clamp(0.0, 1.0),
            material.roughness.clamp(0.04, 1.0),
            material.alpha_cutoff.clamp(0.0, 1.0),
            0.0,
        ],
    })
}

fn decal_material_params(world: &World, decal: &Decal) -> DecalMaterialParams {
    let Some(materials) = world.get_resource::<MaterialStore>() else {
        return DecalMaterialParams::default();
    };

    let id = MaterialId(decal.material);
    if let Some(material) = materials.get::<PbrMaterial>(id) {
        return DecalMaterialParams {
            base_color: material.base_color,
            metallic: material.metallic,
            roughness: material.roughness,
            alpha_cutoff: alpha_cutoff(material.alpha_mode),
        };
    }

    if let Some(material) = materials.get::<UnlitMaterial>(id) {
        return DecalMaterialParams {
            base_color: material.base_color,
            metallic: 0.0,
            roughness: 0.5,
            alpha_cutoff: alpha_cutoff(material.alpha_mode),
        };
    }

    DecalMaterialParams::default()
}

fn alpha_cutoff(alpha_mode: AlphaMode) -> f32 {
    match alpha_mode {
        AlphaMode::Cutoff(cutoff) => cutoff,
        AlphaMode::Opaque | AlphaMode::Blend => 0.0,
    }
}

fn create_depth_bind_group_layout(
    device: &acacia_gpu::GpuDevice,
) -> Result<acacia_gpu::api::BindGroupLayout, acacia_gpu::GpuError> {
    device.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
        label: Some("decal_depth"),
        entries: &[acacia_gpu::api::BindGroupLayoutEntry {
            binding: 0,
            visibility: acacia_gpu::api::ShaderStages::FRAGMENT,
            ty: acacia_gpu::api::BindingType::Texture {
                sample_type: acacia_gpu::api::TextureSampleType::Float { filterable: false },
                view_dimension: acacia_gpu::api::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        }],
    })
}

fn create_decal_bind_group_layout(
    device: &acacia_gpu::GpuDevice,
) -> Result<acacia_gpu::api::BindGroupLayout, acacia_gpu::GpuError> {
    device.create_bind_group_layout(&acacia_gpu::api::BindGroupLayoutDescriptor {
        label: Some("decal_uniforms"),
        entries: &[acacia_gpu::api::BindGroupLayoutEntry {
            binding: 0,
            visibility: acacia_gpu::api::ShaderStages::VERTEX
                | acacia_gpu::api::ShaderStages::FRAGMENT,
            ty: acacia_gpu::api::BindingType::Buffer {
                ty: acacia_gpu::api::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    })
}

fn create_decal_pipeline(
    device: &acacia_gpu::GpuDevice,
    shader_module: &acacia_gpu::api::ShaderModule,
    camera_layout: &acacia_gpu::api::BindGroupLayout,
    depth_layout: &acacia_gpu::api::BindGroupLayout,
    decal_layout: &acacia_gpu::api::BindGroupLayout,
    sample_count: u32,
    channels: DecalChannels,
) -> Result<acacia_gpu::api::RenderPipeline, acacia_gpu::GpuError> {
    let pipeline_layout =
        device.create_pipeline_layout(&acacia_gpu::api::PipelineLayoutDescriptor {
            label: Some("decal_projection_pipeline"),
            bind_group_layouts: &[Some(camera_layout), Some(depth_layout), Some(decal_layout)],
            immediate_size: 0,
        })?;

    device.create_render_pipeline(&acacia_gpu::api::RenderPipelineDescriptor {
        label: Some("decal_projection"),
        layout: Some(&pipeline_layout),
        vertex: acacia_gpu::api::VertexState {
            module: shader_module,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(acacia_gpu::api::FragmentState {
            module: shader_module,
            entry_point: Some("fs_main"),
            targets: &[
                Some(acacia_gpu::api::ColorTargetState {
                    format: acacia_gpu::api::TextureFormat::Rgba8Unorm,
                    blend: Some(acacia_gpu::api::BlendState::ALPHA_BLENDING),
                    // The color only: the surface's albedo alpha stays as it
                    // wrote it.
                    write_mask: if channels.contains(DecalChannels::ALBEDO) {
                        acacia_gpu::api::ColorWrites::COLOR
                    } else {
                        acacia_gpu::api::ColorWrites::empty()
                    },
                }),
                Some(acacia_gpu::api::ColorTargetState {
                    format: acacia_gpu::api::TextureFormat::Rgba16Float,
                    blend: Some(acacia_gpu::api::BlendState::ALPHA_BLENDING),
                    // The normal only: alpha holds the surface's occlusion,
                    // which the decal leaves as the surface wrote it.
                    write_mask: if channels.contains(DecalChannels::NORMAL) {
                        acacia_gpu::api::ColorWrites::COLOR
                    } else {
                        acacia_gpu::api::ColorWrites::empty()
                    },
                }),
                Some(acacia_gpu::api::ColorTargetState {
                    // Rg8Unorm: R=metallic, G=roughness. Alpha-blend (decal
                    // coverage in fragment .a) so decals modulate roughness by
                    // coverage like albedo/normal. GREEN keeps metallic intact.
                    format: acacia_gpu::api::TextureFormat::Rg8Unorm,
                    blend: Some(acacia_gpu::api::BlendState::ALPHA_BLENDING),
                    write_mask: if channels.contains(DecalChannels::ROUGHNESS) {
                        acacia_gpu::api::ColorWrites::GREEN
                    } else {
                        acacia_gpu::api::ColorWrites::empty()
                    },
                }),
            ],
            compilation_options: Default::default(),
        }),
        primitive: acacia_gpu::api::PrimitiveState {
            topology: acacia_gpu::api::PrimitiveTopology::TriangleList,
            front_face: acacia_gpu::api::FrontFace::Ccw,
            cull_mode: Some(acacia_gpu::api::Face::Front),
            ..Default::default()
        },
        depth_stencil: None,
        multisample: acacia_gpu::api::MultisampleState {
            count: sample_count,
            ..Default::default()
        },
        multiview_mask: None,
        cache: None,
    })
}

const _: () = assert!(std::mem::size_of::<DecalUniforms>() == 176);
const _: () = assert!(std::mem::size_of::<DecalUniforms>().is_multiple_of(16));

#[cfg(test)]
#[path = "tests/decal_feature/mod.rs"]
mod tests;
