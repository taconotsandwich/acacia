use acacia_core::engine::EntityBits;
use std::sync::{Arc, Mutex};

use super::super::{NO_EXTRA, bare_mixed_app, pixel, render, world_space_app};
use super::{FACE, face_view, shadow_occluder, sun, white};
use acacia_app::FrameExecution;
use acacia_ecs::{Active, Entity, With};
use acacia_gpu::api::{
    CommandEncoderDescriptor, RenderPassDepthStencilAttachment, RenderPassDescriptor, TexelCopyBufferInfo,
    TexelCopyTextureInfo, Texture,
};
use acacia_gpu::{
    BindGroupStore, BufferPool, BufferStore, GpuDevice, GpuTextureId, PipelineCache, SamplerCache, TexturePool,
    TextureStore,
};
use acacia_light3d::shadow::ShadowUniformBuffer;
use acacia_light3d::{ShadowConfig, ShadowState};
use acacia_material::shadow_feature::{AcaciaShadowFeature, ShadowCasters, ShadowDepthPipelineRes};
use acacia_render::RenderPassEvent;
use acacia_render::{AcaciaRenderFeature, CameraClearMode, MultiviewSupport, engine::RhiRenderGraph};
use acacia_render3d::Camera3D;
use acacia_rhi::{AttachmentOps, BufferDescriptor, LoadOp, StoreOp, TextureViewDescriptor, TextureViewDimension};
use acacia_rhi::{
    BufferDataLayout, BufferUsages, COPY_BYTES_PER_ROW_ALIGNMENT, Extent3d, TextureAspect, TextureDimension,
    TextureFormat, TextureUsages,
};
use acacia_shader::ShaderVariantCache;
use glam::Vec3;

fn seeded_depth(gpu: &GpuDevice, textures: &mut TextureStore, size: u32, layers: u32, value: f32) -> GpuTextureId {
    let handle = textures.create(
        gpu,
        &acacia_rhi::TextureDescriptor::new(
            Extent3d {
                width: size,
                height: size,
                depth_or_array_layers: layers,
            },
            TextureDimension::D2,
            TextureFormat::Depth32Float,
            TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
        )
        .with_label("seeded shadow depth"),
    );
    let texture = textures.texture(handle).unwrap();
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("seed stale shadow depth"),
    });
    for layer in 0..layers {
        let view = texture.create_view(&TextureViewDescriptor {
            dimension: Some(TextureViewDimension::D2),
            base_array_layer: layer,
            array_layer_count: Some(1),
            ..Default::default()
        });
        encoder.begin_render_pass(&RenderPassDescriptor {
            depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                view: &view,
                depth_ops: Some(AttachmentOps {
                    load: LoadOp::Clear(value),
                    store: StoreOp::Store,
                }),
                stencil_ops: None,
            }),
            ..Default::default()
        });
    }
    gpu.submit(encoder.finish()).unwrap();
    handle
}

fn depths(gpu: &GpuDevice, texture: &Texture, size: u32, layers: u32) -> Vec<f32> {
    let row = (size * 4).div_ceil(COPY_BYTES_PER_ROW_ALIGNMENT) * COPY_BYTES_PER_ROW_ALIGNMENT;
    let staging = gpu
        .create_buffer(&BufferDescriptor::labeled(
            "shadow depth readback",
            u64::from(row * size * layers),
            BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        ))
        .unwrap();
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("read shadow depth"),
    });
    encoder.copy_texture_to_buffer(
        TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: Default::default(),
            aspect: TextureAspect::DepthOnly,
        },
        TexelCopyBufferInfo {
            buffer: &staging,
            layout: BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(row),
                rows_per_image: Some(size),
            },
        },
        Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: layers,
        },
    );
    let submission = gpu.submit(encoder.finish()).unwrap();
    let mut values = Vec::new();
    pollster::block_on(
        gpu.map_buffer(&staging, 0..staging.size(), Some(submission), |bytes: &[u8]| {
            for row_bytes in bytes.chunks_exact(row as usize) {
                values.extend(
                    row_bytes[..(size * 4) as usize]
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|v| f32::from_le_bytes(*v)),
                );
            }
        }),
    )
    .unwrap();
    values
}

fn shadow_output(gpu: &GpuDevice, array: bool, casters: bool, contribute: bool) -> Vec<f32> {
    let (mut app, camera) = if casters {
        let (mut app, _, camera, _) = world_space_app(gpu, 1, white(), NO_EXTRA);
        face_view(&mut app, camera, 120.0);
        shadow_occluder(&mut app, FACE + Vec3::new(-20.0, 0.0, 20.0), 8.0);
        (app, camera)
    } else {
        let (app, _, camera) = bare_mixed_app(gpu, false);
        (app, camera)
    };
    let config = ShadowConfig {
        atlas_size: if casters { 128 } else { 8 },
        cascade_count: 2,
        ..Default::default()
    };
    app.world
        .get_component_mut::<Camera3D>(camera)
        .unwrap()
        .set_clear_mode(CameraClearMode::DontClear);
    sun(&mut app);
    let model_layout = app.world.resource::<ShadowDepthPipelineRes>().model_bg_layout;
    let shaders = app.world.resource::<ShaderVariantCache>().library().clone();
    let mut buffers = app.world.remove_resource::<BufferStore>().unwrap();
    let pipeline = ShadowDepthPipelineRes::new(
        gpu,
        &shaders,
        &mut buffers,
        &app.world.resource::<BindGroupStore>(),
        model_layout,
        &config,
    )
    .unwrap();
    app.world.insert_resource(ShadowUniformBuffer {
        buffer: pipeline.shadow_uniform_buffer,
    });
    app.world.insert_resource(pipeline);
    app.world.insert_resource(buffers);
    app.world.insert_resource(config.clone());
    app.run_frame(FrameExecution::UpdateAndRender);
    assert_eq!(app.world.resource::<ShadowState>().cascades.len(), 2);
    if !casters {
        app.world.insert_resource(ShadowCasters::default());
    }
    app.world.insert_resource(MultiviewSupport(if array { 2 } else { 0 }));

    let size = if array {
        acacia_material::shadow_feature::cascade_array_resolution(&config, 2)
    } else {
        config.atlas_size
    };
    let layers = if array { 2 } else { 1 };
    let name = if array { "shadow_cascades" } else { "shadow_atlas" };
    let mut textures = app.world.remove_resource::<TextureStore>().unwrap();
    let mut buffers = app.world.remove_resource::<BufferStore>().unwrap();
    let seed = if casters { 1.0 } else { 0.5 };
    let handle = seeded_depth(gpu, &mut textures, size, layers, seed);
    assert!(
        depths(gpu, textures.texture(handle).unwrap(), size, layers)
            .iter()
            .all(|v| *v == seed)
    );
    let mut graph = RhiRenderGraph::new(size, size);
    graph.import_texture(name, handle);
    graph.set_depth_clear(false);
    acacia_render::engine::run_feature_passes(&AcaciaShadowFeature, &mut graph, &app.world);
    if contribute {
        assert!(array);
        graph.add_pass("terrain_layer_contribution", |builder| {
            builder.read_depth("shadow_cascades");
            builder.write_depth_array_layer("shadow_cascades", TextureFormat::Depth32Float, size, layers, 0);
            builder.set_execute(|_, _| {});
        });
    }
    if array {
        graph.add_pass("observe_shadow_outputs", |builder| {
            builder.read("shadow_atlas");
            builder.read("shadow_cascades");
            builder.write_color("observed_shadows", TextureFormat::Rgba8Unorm);
            builder.set_execute(|_, _| {});
        });
        graph.set_output("observed_shadows");
    } else {
        graph.set_output(name);
    }
    let pass_names: Vec<_> = (0..graph.pass_count()).map(|n| graph.pass(n).unwrap().name()).collect();
    assert!(pass_names.contains(&if array { "shadow_cascades" } else { "shadow_csm" }));
    graph
        .execute_with_world(
            gpu,
            &mut TexturePool::new(),
            &mut BufferPool::new(),
            &mut textures,
            &mut buffers,
            &app.world.resource::<PipelineCache>(),
            &app.world.resource::<BindGroupStore>(),
            &app.world.resource::<SamplerCache>(),
            &app.world,
        )
        .unwrap();
    let result = depths(gpu, textures.texture(handle).unwrap(), size, layers);
    assert_eq!(result.len(), (size * size * layers) as usize);
    app.world.insert_resource(textures);
    app.world.insert_resource(buffers);
    result
}

#[test]
fn shadow_atlas_first_writer_clears_dont_clear_depth_without_casters() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let values = shadow_output(&gpu, false, false, false);
    assert!(
        values.iter().all(|v| *v == 1.0),
        "empty atlas retained seeded stale depth: {values:?}"
    );
}

#[test]
fn shadow_array_first_writer_clears_dont_clear_depth_without_casters() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    if !gpu.supports_multiview() || gpu.max_multiview_view_count() < 2 {
        println!("directional-array clear requires two-view multiview; atlas remains independently selected");
        return;
    }
    let values = shadow_output(&gpu, true, false, false);
    assert!(
        values.iter().all(|v| *v == 1.0),
        "empty array retained seeded stale depth: {values:?}"
    );
}

struct ReceiverFrame {
    depth: GpuTextureId,
    albedo: GpuTextureId,
    submitted_entities: Vec<u32>,
    clears_depth: bool,
}

struct ReceiverDepthClear;

impl AcaciaRenderFeature for ReceiverDepthClear {
    fn id(&self) -> &'static str {
        "fixture::receiver_depth_clear"
    }

    fn event(&self) -> Option<RenderPassEvent> {
        Some(RenderPassEvent::GBuffer)
    }

    fn order(&self) -> i32 {
        -100
    }

    fn name(&self) -> &str {
        "Receiver depth clear"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, world| {
            let format = world
                .resource::<acacia_render::target_settings::RenderTargetSettings>()
                .depth_format;
            graph.add_pass("receiver_scene_depth_clear", |builder| {
                builder.write_depth("depth", format);
                builder.clear_depth_attachment();
                builder.set_execute(|_, _| {});
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for ReceiverDepthClear {}

struct ReceiverObserver(Arc<Mutex<Vec<ReceiverFrame>>>);

impl AcaciaRenderFeature for ReceiverObserver {
    fn id(&self) -> &'static str {
        "fixture::receiver_observer"
    }

    fn name(&self) -> &str {
        "Receiver observer"
    }

    fn add_passes(&self, graph: &mut acacia_render::RenderGraph, ctx: &acacia_render::RenderGraphContext<'_>) {
        let _ = acacia_render::engine::with_rhi_and_world(graph, ctx, |graph, _world| {
            if !graph.has_resource("depth") || !graph.has_resource("albedo") {
                return;
            }
            let frames = self.0.clone();
            graph.add_compute_pass("observe_receiver", |builder| {
                let depth_id = builder.read("depth");
                let albedo_id = builder.read("albedo");
                builder.set_side_effect();
                builder.set_compute_execute_with_world(move |_, world, resources| {
                    let handle = |id| {
                        resources
                            .allocations
                            .texture_handle(id)
                            .expect("the real scene attachment")
                    };
                    let submitted_entities = world
                        .resource::<acacia_material::DrawLists>()
                        .gbuffer
                        .iter()
                        .map(|command| command.entity_index)
                        .collect();
                    frames.lock().unwrap().push(ReceiverFrame {
                        depth: handle(depth_id),
                        albedo: handle(albedo_id),
                        submitted_entities,
                        clears_depth: world
                            .resource::<acacia_render::camera::CurrentRenderCameraOutput>()
                            .clears_depth,
                    });
                });
            });
        });
    }
}

impl acacia_render::engine::NativeRenderFeature for ReceiverObserver {}

fn packed_albedo_pixel(gpu: &GpuDevice, texture: &Texture, x: u32, y: u32) -> [u8; 4] {
    let staging = gpu
        .create_buffer(&BufferDescriptor::labeled(
            "packed receiver albedo",
            8,
            BufferUsages::MAP_READ | BufferUsages::COPY_DST,
        ))
        .unwrap();
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("read packed receiver albedo"),
    });
    encoder.copy_texture_to_buffer(
        TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: acacia_rhi::Origin3d { x, y, z: 0 },
            aspect: TextureAspect::All,
        },
        TexelCopyBufferInfo {
            buffer: &staging,
            layout: BufferDataLayout {
                offset: 0,
                bytes_per_row: None,
                rows_per_image: None,
            },
        },
        Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    let submission = gpu.submit(encoder.finish()).unwrap();
    let mut albedo = [0; 4];
    pollster::block_on(gpu.map_buffer(&staging, 0..8, Some(submission), |bytes: &[u8]| {
        // gbuffer_pack_albedo stores RG and BA as two packed 16-bit words.
        // The remaining two words carry GI metadata rather than color.
        let rg = u16::from_le_bytes([bytes[0], bytes[1]]);
        let ba = u16::from_le_bytes([bytes[2], bytes[3]]);
        albedo = [rg as u8, (rg >> 8) as u8, ba as u8, (ba >> 8) as u8];
    }))
    .unwrap();
    albedo
}

fn receiver_sample(
    app: &acacia_app::App,
    gpu: &GpuDevice,
    frames: &Arc<Mutex<Vec<ReceiverFrame>>>,
    receiver: Entity,
) -> (f32, [u8; 4], bool) {
    let mut observed = std::mem::take(&mut *frames.lock().unwrap());
    assert_eq!(observed.len(), 1, "one observed 3D receiver output");
    let frame = observed.pop().unwrap();
    assert!(
        frame.submitted_entities.contains(&receiver.index()),
        "receiver {} must be submitted: {:?}",
        receiver.index(),
        frame.submitted_entities
    );
    let textures = app.world.resource::<TextureStore>();
    let depth = depths(gpu, textures.texture(frame.depth).unwrap(), super::super::SIZE, 1)
        [(32 * super::super::SIZE + 32) as usize];
    let albedo = packed_albedo_pixel(gpu, textures.texture(frame.albedo).unwrap(), 32, 32);
    println!(
        "receiver witness: submitted={}, clears_depth={}, depth={depth}, albedo={albedo:?}",
        receiver.index(),
        frame.clears_depth
    );
    (depth, albedo, frame.clears_depth)
}

#[test]
fn dont_clear_directional_shadows_release_a_removed_caster() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, target, camera, _) = world_space_app(&gpu, 1, white(), NO_EXTRA);
    face_view(&mut app, camera, 120.0);
    sun(&mut app);

    let mut receivers = Vec::new();
    app.world
        .query_each::<Entity, Active, (With<acacia_render3d::MeshRenderer>,)>(|entity| receivers.push(entity));
    assert_eq!(receivers.len(), 1, "the existing receiver mesh");
    let receiver = receivers[0];
    let frames = Arc::new(Mutex::new(Vec::new()));
    app.world
        .resource_mut::<acacia_render::AcaciaRenderer>()
        .add_feature(Box::new(ReceiverObserver(frames.clone())));
    let lit = pixel(&render(&mut app, &target, &gpu), 32);
    assert!(lit[1] >= 128 && lit[3] == 255, "positive lit receiver: {lit:?}");

    let (lit_depth, lit_albedo, lit_clears_depth) = receiver_sample(&app, &gpu, &frames, receiver);
    assert!(lit_clears_depth);
    assert!(lit_depth.is_finite() && lit_depth > 0.0 && lit_depth < 1.0);
    assert!(lit_albedo[..3].iter().all(|channel| *channel >= 128));
    app.world
        .get_component_mut::<Camera3D>(camera)
        .unwrap()
        .set_clear_mode(CameraClearMode::DontClear);

    let no_caster = pixel(&render(&mut app, &target, &gpu), 32);
    let (held_depth, held_albedo, clears_depth) = receiver_sample(&app, &gpu, &frames, receiver);
    println!("no-caster control: lit={lit:?}, repeated={no_caster:?}");
    assert!(!clears_depth, "the diagnostic output must remain DontClear");
    assert!(
        (held_depth - lit_depth).abs() <= 1e-6,
        "ordinary scene depth is retained"
    );
    assert_eq!(held_albedo, lit_albedo, "ordinary albedo is retained");

    {
        app.world
            .resource_mut::<acacia_render::AcaciaRenderer>()
            .add_feature(Box::new(ReceiverDepthClear));
    }
    let redrawn = pixel(&render(&mut app, &target, &gpu), 32);
    let (_, redrawn_albedo, clears_depth) = receiver_sample(&app, &gpu, &frames, receiver);
    assert!(!clears_depth, "only the fixture's ordinary-depth pass clears");
    assert_eq!(redrawn_albedo, lit_albedo);
    assert!(
        redrawn.iter().zip(lit).all(|(a, b)| a.abs_diff(b) <= 8),
        "ordinary-depth-only clear redraws the unshadowed receiver: {redrawn:?}, lit {lit:?}"
    );
    let caster = shadow_occluder(&mut app, FACE + Vec3::new(-20.0, 0.0, 20.0), 8.0);
    let shadowed = pixel(&render(&mut app, &target, &gpu), 32);
    let (_, shadowed_albedo, clears_depth) = receiver_sample(&app, &gpu, &frames, receiver);
    assert!(!clears_depth);
    assert_eq!(shadowed_albedo, lit_albedo);
    assert!(
        lit[1] >= shadowed[1].saturating_add(64),
        "caster must shadow receiver: lit {lit:?}, shadowed {shadowed:?}"
    );
    assert!(app.world.despawn(caster));
    let restored = pixel(&render(&mut app, &target, &gpu), 32);
    let (_, restored_albedo, clears_depth) = receiver_sample(&app, &gpu, &frames, receiver);
    assert!(!clears_depth);
    assert_eq!(restored_albedo, lit_albedo);
    assert!(
        restored.iter().zip(lit).all(|(a, b)| a.abs_diff(b) <= 8),
        "removed caster left stale depth: restored {restored:?}, lit {lit:?}"
    );
}

#[test]
fn a_layer_contribution_keeps_real_mesh_shadow_depth() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    if !gpu.supports_multiview() || gpu.max_multiview_view_count() < 2 {
        println!("mesh array contribution requires two-view multiview");
        return;
    }
    let reference = shadow_output(&gpu, true, true, false);
    let first_layer = &reference[..reference.len() / 2];
    assert!(
        first_layer.iter().any(|depth| *depth < 1.0),
        "the first mesh producer must actually write caster depth in layer0"
    );
    let contributed = shadow_output(&gpu, true, true, true);
    assert_eq!(contributed.len(), reference.len());
    assert!(
        contributed
            .iter()
            .zip(&reference)
            .all(|(got, want)| (*got - *want).abs() <= 1e-6),
        "the later layer contribution must keep real mesh depth and the other layer"
    );
}
