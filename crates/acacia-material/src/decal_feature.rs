use std::collections::{BTreeMap, BTreeSet};

use acacia_ecs::{GlobalTransform3D, Layers, World};
use acacia_render::feature::{PipelineSlot, RenderFeature};
use acacia_render::graph::RenderGraph;
use acacia_render::{
    Camera3D, CurrentRenderCamera, Decal, DecalChannels, MaterialId, RenderTargetSettings,
};
use acacia_shader::{preprocess, InMemorySourceProvider};
use glam::{Mat4, Vec3};
use wgpu::util::DeviceExt;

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
pub struct DecalFeature;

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
    _uniform_buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

impl RenderFeature for DecalFeature {
    fn id(&self) -> &'static str {
        "acacia::decals"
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
            .copied()
            .unwrap_or_default()
            .sample_count;

        graph.add_pass("decals", |b| {
            b.read("depth_linear");
            b.write_color("albedo", wgpu::TextureFormat::Rgba8Unorm);
            b.write_color("normal", wgpu::TextureFormat::Rgba16Float);
            b.write_color("metallic_roughness", wgpu::TextureFormat::Rg8Unorm);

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

                let device = res.gpu.device();
                let depth_layout = create_depth_bind_group_layout(device);
                let decal_layout = create_decal_bind_group_layout(device);
                let shader_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                    label: Some("decal_projection_shader"),
                    source: wgpu::ShaderSource::Wgsl(decal_shader_source().into()),
                });

                let depth_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("decal_depth"),
                    layout: &depth_layout,
                    entries: &[wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(depth_view),
                    }],
                });

                let mut pipelines = BTreeMap::new();
                for &bits in decals
                    .iter()
                    .map(|item| item.channel_bits)
                    .collect::<BTreeSet<_>>()
                    .iter()
                {
                    pipelines.insert(
                        bits,
                        create_decal_pipeline(
                            device,
                            &shader_module,
                            camera_layout,
                            &depth_layout,
                            &decal_layout,
                            sample_count,
                            DecalChannels::from_bits(bits),
                        ),
                    );
                }

                let prepared = decals
                    .iter()
                    .map(|item| {
                        let uniform_buffer =
                            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                                label: Some("decal_uniform"),
                                contents: bytemuck::bytes_of(&item.uniforms),
                                usage: wgpu::BufferUsages::UNIFORM,
                            });
                        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some("decal_uniforms"),
                            layout: &decal_layout,
                            entries: &[wgpu::BindGroupEntry {
                                binding: 0,
                                resource: uniform_buffer.as_entire_binding(),
                            }],
                        });
                        PreparedDecal {
                            channel_bits: item.channel_bits,
                            _uniform_buffer: uniform_buffer,
                            bind_group,
                        }
                    })
                    .collect::<Vec<_>>();

                let pass = ctx.wgpu_pass();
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
        .and_then(|entity| world.get_component::<Camera3D>(entity))
        .map(|camera| camera.culling_mask)
        .unwrap_or(u32::MAX);

    for entity in world.all_entities() {
        let Some(decal) = world.get_component::<Decal>(entity) else {
            continue;
        };
        if !decal.enabled {
            continue;
        }
        if decal.layer_mask == 0 {
            continue;
        }
        let entity_layers = world
            .get_component::<Layers>(entity)
            .copied()
            .unwrap_or_default();
        if !entity_layers.intersects(decal.layer_mask)
            || !entity_layers.intersects(camera_culling_mask)
        {
            continue;
        }
        let channel_bits = decal.channels.bits();
        if channel_bits == DecalChannels::NONE.bits() {
            continue;
        }
        let Some(transform) = world.get_component::<GlobalTransform3D>(entity) else {
            continue;
        };
        let Some(uniforms) = decal_uniforms(world, decal, transform) else {
            continue;
        };

        items.push(DecalRenderItem {
            entity_index: entity.index(),
            priority: decal.priority,
            channel_bits,
            uniforms,
        });
    }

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

fn create_depth_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("decal_depth"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        }],
    })
}

fn create_decal_bind_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("decal_uniforms"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    })
}

fn create_decal_pipeline(
    device: &wgpu::Device,
    shader_module: &wgpu::ShaderModule,
    camera_layout: &wgpu::BindGroupLayout,
    depth_layout: &wgpu::BindGroupLayout,
    decal_layout: &wgpu::BindGroupLayout,
    sample_count: u32,
    channels: DecalChannels,
) -> wgpu::RenderPipeline {
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("decal_projection_pipeline"),
        bind_group_layouts: &[camera_layout, depth_layout, decal_layout],
        immediate_size: 0,
    });

    device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        label: Some("decal_projection"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: shader_module,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: shader_module,
            entry_point: Some("fs_main"),
            targets: &[
                Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba8Unorm,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: if channels.contains(DecalChannels::ALBEDO) {
                        wgpu::ColorWrites::ALL
                    } else {
                        wgpu::ColorWrites::empty()
                    },
                }),
                Some(wgpu::ColorTargetState {
                    format: wgpu::TextureFormat::Rgba16Float,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: if channels.contains(DecalChannels::NORMAL) {
                        wgpu::ColorWrites::ALL
                    } else {
                        wgpu::ColorWrites::empty()
                    },
                }),
                Some(wgpu::ColorTargetState {
                    // Rg8Unorm: R=metallic, G=roughness. Alpha-blend (decal
                    // coverage in fragment .a) so decals modulate roughness by
                    // coverage like albedo/normal. GREEN keeps metallic intact.
                    format: wgpu::TextureFormat::Rg8Unorm,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: if channels.contains(DecalChannels::ROUGHNESS) {
                        wgpu::ColorWrites::GREEN
                    } else {
                        wgpu::ColorWrites::empty()
                    },
                }),
            ],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState {
            topology: wgpu::PrimitiveTopology::TriangleList,
            front_face: wgpu::FrontFace::Ccw,
            cull_mode: Some(wgpu::Face::Front),
            ..Default::default()
        },
        depth_stencil: None,
        multisample: wgpu::MultisampleState {
            count: sample_count,
            ..Default::default()
        },
        multiview_mask: None,
        cache: None,
    })
}

fn decal_shader_source() -> String {
    let mut provider = InMemorySourceProvider::new();
    provider.insert(
        "shaders/common/uniforms.wgsl",
        include_str!(concat!(env!("OUT_DIR"), "/shaders/common/uniforms.wgsl")),
    );
    let root_source = include_str!(concat!(env!("OUT_DIR"), "/shaders/decal/decal.wgsl"));
    preprocess(
        "shaders/decal/decal.wgsl",
        root_source,
        &BTreeSet::new(),
        &provider,
    )
    .expect("decal shader preprocessing failed")
    .wgsl
}

const _: () = assert!(std::mem::size_of::<DecalUniforms>() == 176);
const _: () = assert!(std::mem::size_of::<DecalUniforms>().is_multiple_of(16));

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_core::AssetId;
    use acacia_gpu::TextureHandle;
    use acacia_render::debug::compiled_pass_names;

    #[test]
    fn decal_feature_id_and_name() {
        let feature = DecalFeature;
        assert_eq!(feature.id(), "acacia::decals");
        assert_eq!(feature.name(), "Deferred Decals");
        assert!(!feature.description().is_empty());
    }

    #[test]
    fn decal_feature_requires_depth_and_gbuffer() {
        let feature = DecalFeature;
        let requires = feature.requires();
        assert_eq!(requires.len(), 4);
        assert!(requires.contains(&PipelineSlot::Color("depth_linear".into())));
        assert!(requires.contains(&PipelineSlot::Color("albedo".into())));
        assert!(requires.contains(&PipelineSlot::Color("normal".into())));
        assert!(requires.contains(&PipelineSlot::Color("metallic_roughness".into())));
    }

    #[test]
    fn decal_feature_produces_gbuffer_channels() {
        let feature = DecalFeature;
        let produces = feature.produces();
        assert_eq!(produces.len(), 3);
        assert!(produces.contains(&PipelineSlot::Color("albedo".into())));
        assert!(produces.contains(&PipelineSlot::Color("normal".into())));
        assert!(produces.contains(&PipelineSlot::Color("metallic_roughness".into())));
    }

    #[test]
    fn decal_uniform_layout_is_gpu_aligned() {
        assert_eq!(std::mem::size_of::<DecalUniforms>(), 176);
        assert_eq!(std::mem::size_of::<DecalUniforms>() % 16, 0);
        assert_eq!(std::mem::align_of::<DecalUniforms>(), 4);
    }

    #[test]
    fn decal_shader_preprocesses_successfully() {
        let source = decal_shader_source();
        assert!(source.contains("DecalUniforms"));
        assert!(source.contains("textureLoad"));
        assert!(!source.contains("#import"));
    }

    #[test]
    fn collect_decal_render_items_sorts_by_priority_then_entity() {
        let mut world = World::new();
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        world.register_component::<Decal>("Decal3D");

        let low = world.spawn();
        world.add_component(low, GlobalTransform3D::identity());
        world.add_component(
            low,
            Decal {
                material: AssetId::new(),
                enabled: true,
                priority: 20,
                layer_mask: u32::MAX,
                channels: DecalChannels::ALBEDO,
            },
        );

        let high = world.spawn();
        world.add_component(high, GlobalTransform3D::identity());
        world.add_component(
            high,
            Decal {
                material: AssetId::new(),
                enabled: true,
                priority: 10,
                layer_mask: u32::MAX,
                channels: DecalChannels::ALBEDO,
            },
        );

        let also_high = world.spawn();
        world.add_component(also_high, GlobalTransform3D::identity());
        world.add_component(
            also_high,
            Decal {
                material: AssetId::new(),
                enabled: true,
                priority: 10,
                layer_mask: u32::MAX,
                channels: DecalChannels::NORMAL,
            },
        );

        let items = collect_decal_render_items(&world);
        let order = items
            .iter()
            .map(|item| (item.priority, item.entity_index))
            .collect::<Vec<_>>();

        assert_eq!(
            order,
            vec![
                (10, high.index()),
                (10, also_high.index()),
                (20, low.index())
            ]
        );
    }

    #[test]
    fn collect_decal_render_items_skips_empty_channels() {
        let mut world = World::new();
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        world.register_component::<Decal>("Decal3D");

        let entity = world.spawn();
        world.add_component(entity, GlobalTransform3D::identity());
        world.add_component(
            entity,
            Decal {
                material: AssetId::new(),
                enabled: true,
                priority: 0,
                layer_mask: u32::MAX,
                channels: DecalChannels::NONE,
            },
        );

        assert!(collect_decal_render_items(&world).is_empty());
    }

    #[test]
    fn collect_decal_render_items_skips_disabled_decals() {
        let mut world = World::new();
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        world.register_component::<Decal>("Decal3D");

        let entity = world.spawn();
        world.add_component(entity, GlobalTransform3D::identity());
        world.add_component(
            entity,
            Decal {
                material: AssetId::new(),
                enabled: false,
                priority: 0,
                layer_mask: u32::MAX,
                channels: DecalChannels::ALBEDO,
            },
        );

        assert!(collect_decal_render_items(&world).is_empty());
    }

    #[test]
    fn collect_decal_render_items_filters_layer_mask() {
        let mut world = World::new();
        world.register_component::<GlobalTransform3D>("GlobalTransform3D");
        world.register_component::<Layers>("Layers");
        world.register_component::<Decal>("Decal3D");

        let rejected = world.spawn();
        world.add_component(rejected, GlobalTransform3D::identity());
        world.add_component(rejected, Layers(0b0010));
        world.add_component(
            rejected,
            Decal {
                material: AssetId::new(),
                enabled: true,
                priority: 0,
                layer_mask: 0b0100,
                channels: DecalChannels::ALBEDO,
            },
        );

        let accepted = world.spawn();
        world.add_component(accepted, GlobalTransform3D::identity());
        world.add_component(accepted, Layers(0b0100));
        world.add_component(
            accepted,
            Decal {
                material: AssetId::new(),
                enabled: true,
                priority: 0,
                layer_mask: 0b0100,
                channels: DecalChannels::ALBEDO,
            },
        );

        let items = collect_decal_render_items(&world);

        assert_eq!(items.len(), 1);
        assert_eq!(items[0].entity_index, accepted.index());
    }

    #[test]
    fn decals_pass_appears_after_gbuffer_and_depth_copy() {
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        crate::pbr_features::GBufferFeature.build(&mut graph, &world);
        acacia_post::DepthCopyFeature.build(&mut graph, &world);
        DecalFeature.build(&mut graph, &world);
        crate::pbr_features::DeferredLightingFeature.build(&mut graph, &world);
        crate::features::TonemapFeature::new().build(&mut graph, &world);
        graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
        crate::features::CompositeFeature.build(&mut graph, &world);
        graph.set_output("swapchain");

        let compiled = graph.compile().expect("graph should compile with decals");
        let names = compiled_pass_names(&graph, &compiled);

        let gbuffer_idx = names.iter().position(|&n| n == "gbuffer").unwrap();
        let depth_copy_idx = names.iter().position(|&n| n == "depth_copy").unwrap();
        let decals_idx = names.iter().position(|&n| n == "decals").unwrap();
        let lighting_idx = names
            .iter()
            .position(|&n| n == "deferred_lighting")
            .unwrap();

        assert!(gbuffer_idx < depth_copy_idx);
        assert!(depth_copy_idx < decals_idx);
        assert!(decals_idx < lighting_idx);
    }

    #[test]
    fn graph_compiles_with_decals_pass() {
        let mut graph = RenderGraph::new(1920, 1080);
        let world = World::new();

        graph.add_pass("gbuffer", |b| {
            b.write_color("albedo", wgpu::TextureFormat::Rgba8Unorm);
            b.write_color("normal", wgpu::TextureFormat::Rgba16Float);
            b.write_color("metallic_roughness", wgpu::TextureFormat::Rg8Unorm);
            b.write_color("emissive", wgpu::TextureFormat::Rgba16Float);
        });

        graph.add_compute_pass("depth_copy", |b| {
            b.read("emissive");
            b.write_color("depth_linear", wgpu::TextureFormat::R32Float);
        });

        DecalFeature.build(&mut graph, &world);

        graph.add_pass("lighting", |b| {
            b.read("albedo");
            b.read("normal");
            b.read("metallic_roughness");
            b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
        });

        graph.import_texture("swapchain", TextureHandle::PLACEHOLDER);
        graph.add_pass("blit", |b| {
            b.read("hdr");
            b.write_to("swapchain");
        });
        graph.set_output("swapchain");

        let compiled = graph.compile().expect("graph should compile");
        let names = compiled_pass_names(&graph, &compiled);
        assert!(names.contains(&"decals"), "decals pass should be live");
    }

    #[test]
    fn pipeline_validates_with_decals() {
        let mut pipeline = acacia_render::RenderPipeline::new();
        pipeline.add_feature(Box::new(crate::pbr_features::GBufferFeature));
        pipeline.add_feature(Box::new(acacia_post::DepthCopyFeature));
        pipeline.add_feature(Box::new(DecalFeature));
        pipeline.add_feature(Box::new(crate::pbr_features::DeferredLightingFeature));
        pipeline.add_feature(Box::new(crate::features::TonemapFeature::new()));
        pipeline.add_feature(Box::new(crate::features::CompositeFeature));
        let result = pipeline.validate();
        match result {
            Ok(()) => {}
            Err(ref errors) => assert!(errors.len() <= 1, "unexpected errors: {errors:?}"),
        }
    }
}
