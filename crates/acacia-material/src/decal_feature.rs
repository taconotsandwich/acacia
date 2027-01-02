use acacia_core::engine::EntityBits;
use acacia_core::engine::ToGlam;
use std::collections::{BTreeMap, BTreeSet};

use acacia_ecs::{Active, Entity, RenderLayers, World, WorldTransform3D};
use acacia_gpu::StreamedBuffers;
use acacia_render::RenderPassEvent;
use acacia_render::engine::RhiRenderGraph;
use acacia_render::feature::{AcaciaRenderFeature, PipelineSlot, RenderingPath, RenderingPaths};
use acacia_render::{CurrentRenderCamera, RenderTargetSettings};
use acacia_render3d::engine::{
    MaterialBindingLayouts, MaterialOverrideEntry, MaterialOverrideValue, MaterialOverridesState,
};
use acacia_render3d::{Camera3D, Decal, DecalChannels, MaterialId, MaterialOverrides, pbr_material_keys};
use acacia_shader::PipelineBatch;
use glam::{Mat4, Vec3};

use crate::camera_uniforms::CameraUniformBuffer;
use crate::material::MaterialStore;
use crate::pbr::PbrMaterial;
use crate::unlit::UnlitMaterial;
use acacia_core::AlphaMode;

pub(crate) mod codec;
mod gpu;
use gpu::{create_decal_bind_group_layout, create_decal_pipeline, create_depth_bind_group_layout};

const DECAL_VERTEX_COUNT: u32 = 36;
const MIN_DECAL_SCALE: f32 = 1.0e-5;

/// Deferred decals projected onto the GBuffer.
///
/// Decals read the copied depth texture, reconstruct the shaded surface's world
/// position, clip that position against the decal entity's oriented box, and
/// write the selected GBuffer channels.
pub struct AcaciaDecalFeature {
    /// The uniforms of each decal, in the order the decals draw.
    uniforms: StreamedBuffers,
}

impl AcaciaDecalFeature {
    pub fn new() -> Self {
        Self {
            uniforms: StreamedBuffers::new("decal_uniform", acacia_rhi::BufferUsages::UNIFORM),
        }
    }
}

impl Default for AcaciaDecalFeature {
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
    /// In sRGB, as the material and its overrides hold it.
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

impl AcaciaRenderFeature for AcaciaDecalFeature {
    fn id(&self) -> &'static str {
        "acacia::decal"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::AfterGBuffer)
    }

    fn order(&self) -> i32 {
        100
    }

    // Decals draw into the G-buffer, which only the deferred path writes.
    fn rendering_paths(&self) -> RenderingPaths {
        RenderingPaths::only(RenderingPath::Deferred)
    }

    fn name(&self) -> &str {
        "Decals"
    }

    fn description(&self) -> &str {
        "Projects decals onto deferred GBuffer attachments"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let sample_count = world
                .get_resource::<RenderTargetSettings>()
                .map(|settings| *settings)
                .unwrap_or_default()
                .sample_count;
            let shader_package = world
                .get_resource::<acacia_shader::ShaderVariantCache>()
                .and_then(|cache| crate::shader_package::fixed(cache.library(), "decal").ok());
            let uniforms = self.uniforms.clone();

            codec::build(graph, world, true);
            graph.add_pass("decals", |b| {
                let depth_id = b.read("depth_linear");
                b.write_color("decal_albedo", acacia_rhi::TextureFormat::Rgba8Unorm);
                b.write_color("decal_normal", acacia_rhi::TextureFormat::Rgba16Float);
                b.write_color("decal_mr", acacia_rhi::TextureFormat::Rg8Unorm);

                b.write_color("decal_normal_hit", acacia_rhi::TextureFormat::R8Uint);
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
                    let Ok(shader_module) = device.create_shader_module(&acacia_gpu::api::ShaderModuleDescriptor {
                        label: Some("decal_projection_shader"),
                        package: shader_package,
                    }) else {
                        tracing::warn!("decals: shader package creation failed");
                        return;
                    };

                    let Ok(depth_bg) = device.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                        lifetime: acacia_rhi::BindGroupLifetime::Transient,
                        label: Some("decal_depth"),
                        layout: &depth_layout,
                        entries: &[acacia_gpu::api::BindGroupEntry {
                            binding: 0,
                            resource: acacia_gpu::api::BindingResource::TextureView(depth_view),
                        }],
                    }) else {
                        tracing::warn!("decals: depth bind group creation failed");
                        return;
                    };

                    let mut batch = PipelineBatch::default();
                    let mut pipelines = BTreeMap::new();
                    for &bits in decals
                        .iter()
                        .map(|item| item.channel_bits)
                        .collect::<BTreeSet<_>>()
                        .iter()
                    {
                        let pipeline = batch.take(create_decal_pipeline(
                            device,
                            &shader_module,
                            camera_layout,
                            &depth_layout,
                            &decal_layout,
                            sample_count,
                            DecalChannels::from_bits(bits),
                        ));
                        pipelines.extend(pipeline.map(|pipeline| (bits, pipeline)));
                    }
                    if let Err(error) = batch.finish() {
                        if !error.is_pipeline_not_ready() {
                            tracing::warn!(%error, "decals: pipeline creation failed");
                        }
                        return;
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
                        let Ok(bind_group) = device.create_bind_group(&acacia_gpu::api::BindGroupDescriptor {
                            lifetime: acacia_rhi::BindGroupLifetime::Transient,
                            label: Some("decal_uniforms"),
                            layout: &decal_layout,
                            entries: &[acacia_gpu::api::BindGroupEntry {
                                binding: 0,
                                resource: uniform_buffer.as_entire_binding(),
                            }],
                        }) else {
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
            codec::build(graph, world, false);
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for AcaciaDecalFeature {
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
}

fn collect_decal_render_items(world: &World) -> Vec<DecalRenderItem> {
    let mut items = Vec::new();
    let camera_culling_mask = world
        .get_resource::<CurrentRenderCamera>()
        .and_then(|current| current.entity)
        .and_then(|entity| world.query_one::<&Camera3D, Active, ()>(entity))
        .map(|camera| camera.get().culling_mask().value())
        .unwrap_or(u32::MAX);

    type DecalRow<'a> = (
        Entity,
        &'a Decal,
        Option<&'a MaterialOverrides>,
        Option<&'a RenderLayers>,
        &'a WorldTransform3D,
    );
    world.query_each::<DecalRow<'_>, Active, ()>(|(entity, decal, overrides, layers, transform)| {
        if decal.layer_mask().value() == 0 {
            return;
        }
        let entity_layers = layers.copied().unwrap_or_default();
        if !entity_layers.intersects(decal.layer_mask().value()) || !entity_layers.intersects(camera_culling_mask) {
            return;
        }
        let channel_bits = decal.channels().bits();
        if channel_bits == DecalChannels::NONE.bits() {
            return;
        }
        let Some(uniforms) = decal_uniforms(world, decal, overrides, transform) else {
            return;
        };

        items.push(DecalRenderItem {
            entity_index: entity.index(),
            priority: decal.priority(),
            channel_bits,
            uniforms,
        });
    });

    items.sort_by_key(|item| (item.priority, item.entity_index));
    items
}

fn decal_uniforms(
    world: &World,
    decal: &Decal,
    overrides: Option<&MaterialOverrides>,
    transform: &WorldTransform3D,
) -> Option<DecalUniforms> {
    if !transform.scale().x.is_finite()
        || !transform.scale().y.is_finite()
        || !transform.scale().z.is_finite()
        || transform.scale().x.abs() <= MIN_DECAL_SCALE
        || transform.scale().y.abs() <= MIN_DECAL_SCALE
        || transform.scale().z.abs() <= MIN_DECAL_SCALE
    {
        return None;
    }

    let decal_to_world = Mat4::from_scale_rotation_translation(
        transform.scale().to_glam(),
        transform.rotation().to_glam(),
        transform.position().to_glam(),
    );
    let world_to_decal = decal_to_world.inverse();
    if !world_to_decal.to_cols_array().iter().all(|value| value.is_finite()) {
        return None;
    }

    let material = decal_material_params(world, decal, overrides);
    let [red, green, blue, alpha] = material.base_color;
    let projection_normal = (transform.rotation().to_glam() * Vec3::Y).normalize_or_zero();

    Some(DecalUniforms {
        world_to_decal: world_to_decal.to_cols_array_2d(),
        decal_to_world: decal_to_world.to_cols_array_2d(),
        base_color: acacia_core::engine::color(red, green, blue, alpha)
            .to_linear()
            .to_array(),
        projection_normal: [projection_normal.x, projection_normal.y, projection_normal.z, alpha],
        material: [
            material.metallic.clamp(0.0, 1.0),
            material.roughness.clamp(0.04, 1.0),
            material.alpha_cutoff.clamp(0.0, 1.0),
            0.0,
        ],
    })
}

/// The material values `decal` draws: its material's own, with the overrides
/// bound to that material's layout over them.
fn decal_material_params(world: &World, decal: &Decal, overrides: Option<&MaterialOverrides>) -> DecalMaterialParams {
    let Some(materials) = world.get_resource::<MaterialStore>() else {
        return DecalMaterialParams::default();
    };
    let id = MaterialId::from(decal.material());
    let (mut params, alpha_mode) = material_params(&materials, id);
    if let Some(overrides) = overrides
        && let Some(layouts) = world.get_resource::<MaterialBindingLayouts>()
        && let Some(layout) = layouts.layout(id)
    {
        let entries = MaterialOverridesState::of(overrides).drawn_entries(layout.signature());
        apply_overrides(&mut params, alpha_mode, entries);
    }
    params
}

/// Write the values a decal reads. Every built-in kind hashes a property name
/// to one key, and a set holds only keys its material's kind has.
fn apply_overrides(params: &mut DecalMaterialParams, alpha_mode: AlphaMode, entries: &[MaterialOverrideEntry]) {
    for entry in entries {
        let MaterialOverrideValue::Uniform { words, .. } = entry.value() else {
            continue;
        };
        let value = words.map(f32::from_bits);
        match entry.key() {
            pbr_material_keys::BASE_COLOR => params.base_color = value,
            pbr_material_keys::METALLIC => params.metallic = value[0],
            pbr_material_keys::ROUGHNESS => params.roughness = value[0],
            pbr_material_keys::ALPHA_CUTOFF if matches!(alpha_mode, AlphaMode::Cutoff(_)) => {
                params.alpha_cutoff = value[0];
            }
            _ => {}
        }
    }
}

/// The values of the material `id`, and its alpha mode; a white, rough
/// surface for a material decals cannot draw.
fn material_params(materials: &MaterialStore, id: MaterialId) -> (DecalMaterialParams, AlphaMode) {
    if let Some(material) = materials.get::<PbrMaterial>(id) {
        let params = DecalMaterialParams {
            base_color: [
                material.base_color.r(),
                material.base_color.g(),
                material.base_color.b(),
                material.base_color.a(),
            ],
            metallic: material.metallic,
            roughness: material.roughness,
            alpha_cutoff: alpha_cutoff(material.alpha_mode),
        };
        return (params, material.alpha_mode);
    }

    if let Some(material) = materials.get::<UnlitMaterial>(id) {
        let params = DecalMaterialParams {
            base_color: [
                material.base_color.r(),
                material.base_color.g(),
                material.base_color.b(),
                material.base_color.a(),
            ],
            metallic: 0.0,
            roughness: 0.5,
            alpha_cutoff: alpha_cutoff(material.alpha_mode),
        };
        return (params, material.alpha_mode);
    }

    (DecalMaterialParams::default(), AlphaMode::Opaque)
}

fn alpha_cutoff(alpha_mode: AlphaMode) -> f32 {
    match alpha_mode {
        AlphaMode::Cutoff(cutoff) => cutoff,
        AlphaMode::Opaque | AlphaMode::Blend => 0.0,
    }
}

const _: () = assert!(std::mem::size_of::<DecalUniforms>() == 176);
const _: () = assert!(std::mem::size_of::<DecalUniforms>().is_multiple_of(16));

#[cfg(test)]
#[path = "tests/decal_feature/mod.rs"]
mod tests;
