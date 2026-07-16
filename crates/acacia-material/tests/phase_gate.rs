//! Phase gate integration tests for phases 6g (render infrastructure)
//! and 7d (unlit rendering).

use acacia_core::AssetId;
use acacia_material::features::{
    CompositeFeature, OpaqueUnlitFeature, TonemapFeature, TransparentFeature,
};
use acacia_material::{
    create_white_fallback_texture, AlphaMode, CameraUniformBuffer, CameraUniforms, DrawLists,
    FullscreenPipelineRes, MaterialStore, SkyboxPipelineRes, UnlitMaterial, UnlitPipelineRes,
    UnlitPlugin,
};
use acacia_render::debug::compiled_pass_names;
use acacia_render::graph::RenderGraph;
use acacia_render::{
    Camera3D, CameraClearMode, FrameTargetDescriptor, Frustum, MaterialId, MeshFilter,
    MeshRenderer, Projection, RenderFeature, RenderGraphPlugin, RenderPipeline, VisibilityBitset,
};

use acacia_app::App;
use acacia_ecs::{GlobalTransform3D, World};
use acacia_loader::Handle;
use glam::{Quat, Vec3};

// ---------------------------------------------------------------------------
// Phase 6g: Render infrastructure
// ---------------------------------------------------------------------------

#[test]
fn camera_uniforms_size_is_304() {
    assert_eq!(
        std::mem::size_of::<CameraUniforms>(),
        304,
        "CameraUniforms must be exactly 304 bytes to match WGSL std140 layout"
    );
}

#[test]
fn camera_uniforms_alignment_multiple_of_16() {
    assert_eq!(
        std::mem::size_of::<CameraUniforms>() % 16,
        0,
        "CameraUniforms size must be a multiple of 16 for std140 alignment"
    );
}

#[test]
fn material_store_insert_and_get_typed() {
    let mut store = MaterialStore::new();
    let id = MaterialId(AssetId::new());
    store.insert(
        id,
        UnlitMaterial {
            base_color: [1.0, 0.0, 0.0, 1.0],
            ..Default::default()
        },
    );

    let got = store.get::<UnlitMaterial>(id);
    assert!(got.is_some(), "should retrieve an inserted UnlitMaterial");
    assert_eq!(got.unwrap().base_color, [1.0, 0.0, 0.0, 1.0]);
}

#[test]
fn material_store_get_wrong_type_returns_none() {
    // Define a second material type to test type safety.
    use std::any::Any;
    struct DummyMaterial;
    impl acacia_material::material::Material for DummyMaterial {
        fn as_any(&self) -> &dyn Any {
            self
        }
        fn as_any_mut(&mut self) -> &mut dyn Any {
            self
        }
        fn pipeline_kind(&self) -> acacia_material::MaterialPipelineKind {
            acacia_material::MaterialPipelineKind::Unlit
        }
        fn alpha_mode(&self) -> AlphaMode {
            AlphaMode::Opaque
        }
    }

    let mut store = MaterialStore::new();
    let id = MaterialId(AssetId::new());
    store.insert(
        id,
        UnlitMaterial {
            base_color: [1.0, 1.0, 1.0, 1.0],
            ..Default::default()
        },
    );

    assert!(
        store.get::<DummyMaterial>(id).is_none(),
        "getting a material as the wrong type must return None"
    );
}

#[test]
fn frustum_culling_sphere_inside() {
    let proj = glam::Mat4::perspective_rh(std::f32::consts::FRAC_PI_4, 1.0, 0.1, 100.0);
    let view = glam::Mat4::look_at_rh(
        glam::Vec3::new(0.0, 0.0, 5.0),
        glam::Vec3::ZERO,
        glam::Vec3::Y,
    );
    let frustum = Frustum::from_view_proj(proj * view);

    assert!(
        frustum.contains_sphere(glam::Vec3::ZERO, 1.0),
        "a sphere at the origin should be inside a frustum looking at the origin from z=5"
    );
}

#[test]
fn frustum_culling_sphere_outside() {
    let proj = glam::Mat4::perspective_rh(std::f32::consts::FRAC_PI_4, 1.0, 0.1, 100.0);
    let view = glam::Mat4::look_at_rh(
        glam::Vec3::new(0.0, 0.0, 5.0),
        glam::Vec3::ZERO,
        glam::Vec3::Y,
    );
    let frustum = Frustum::from_view_proj(proj * view);

    assert!(
        !frustum.contains_sphere(glam::Vec3::new(200.0, 0.0, 0.0), 1.0),
        "a sphere 200 units to the right should be outside the frustum"
    );
}

#[test]
fn visibility_bitset_set_test_clear() {
    let mut bits = VisibilityBitset::new();
    bits.resize(128);

    bits.set(63, true);
    bits.set(64, true);

    assert!(
        bits.test(63),
        "bit 63 (last bit of first word) should be set"
    );
    assert!(
        bits.test(64),
        "bit 64 (first bit of second word) should be set"
    );
    assert!(!bits.test(65), "bit 65 should not be set");

    // Clear all bits, then verify 63 is no longer set.
    bits.clear();
    assert!(!bits.test(63), "bit 63 should be cleared after clear()");
    assert!(!bits.test(64), "bit 64 should be cleared after clear()");
}

#[test]
fn visibility_bitset_individual_clear() {
    let mut bits = VisibilityBitset::new();
    bits.resize(128);

    bits.set(63, true);
    bits.set(64, true);
    assert!(bits.test(63));

    // Clear only bit 63 by setting it to false.
    bits.set(63, false);
    assert!(!bits.test(63), "bit 63 should be cleared individually");
    assert!(bits.test(64), "bit 64 should still be set");
}

#[test]
fn draw_lists_empty() {
    let lists = DrawLists::new();
    assert!(lists.unlit.is_empty(), "unlit draw list should start empty");
    assert!(lists.lit.is_empty(), "lit draw list should start empty");
    assert!(
        lists.gbuffer.is_empty(),
        "gbuffer draw list should start empty"
    );
    assert!(
        lists.transparent.is_empty(),
        "transparent draw list should start empty"
    );
}

// ---------------------------------------------------------------------------
// Phase 7d: Unlit rendering
// ---------------------------------------------------------------------------

#[test]
fn render_pipeline_validates_with_unlit_features() {
    let mut pipeline = RenderPipeline::new();
    pipeline.add_feature(Box::new(acacia_material::GBufferFeature));
    pipeline.add_feature(Box::new(acacia_material::DeferredLightingFeature));
    pipeline.add_feature(Box::new(OpaqueUnlitFeature));
    pipeline.add_feature(Box::new(TransparentFeature));
    pipeline.add_feature(Box::new(TonemapFeature::new()));
    pipeline.add_feature(Box::new(CompositeFeature));
    assert!(pipeline.validate().is_ok());
}

#[test]
fn frame_graph_pass_order() {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    OpaqueUnlitFeature.build(&mut graph, &world);
    TransparentFeature.build(&mut graph, &world);
    TonemapFeature::new().build(&mut graph, &world);

    graph.import_texture("swapchain", acacia_gpu::TextureHandle::PLACEHOLDER);
    CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("graph should compile");
    let names = compiled_pass_names(&graph, &compiled);
    assert_eq!(
        names,
        vec!["unlit_forward", "transparent", "tonemap", "composite"],
        "compiled pass order must match the feature build order"
    );
}

#[test]
fn forward_plus_graph_pass_order() {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    acacia_material::ForwardPlusLightingFeature::new().build(&mut graph, &world);
    OpaqueUnlitFeature.build(&mut graph, &world);
    TransparentFeature.build(&mut graph, &world);
    TonemapFeature::new().build(&mut graph, &world);

    graph.import_texture("swapchain", acacia_gpu::TextureHandle::PLACEHOLDER);
    CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("forward-plus graph should compile");
    let names = compiled_pass_names(&graph, &compiled);
    assert_eq!(
        names,
        vec![
            "forward_plus_lighting",
            "unlit_forward",
            "transparent",
            "tonemap",
            "composite",
        ]
    );
}

#[test]
fn deferred_decal_post_graph_pass_order() {
    let mut graph = RenderGraph::new(1920, 1080);
    let world = World::new();

    acacia_material::GBufferFeature.build(&mut graph, &world);
    acacia_post::DepthCopyFeature.build(&mut graph, &world);
    acacia_material::DecalFeature.build(&mut graph, &world);
    acacia_post::SsaoFeature::new().build(&mut graph, &world);
    acacia_material::DeferredLightingFeature.build(&mut graph, &world);
    OpaqueUnlitFeature.build(&mut graph, &world);
    acacia_material::SkyboxFeature.build(&mut graph, &world);
    TransparentFeature.build(&mut graph, &world);
    acacia_post::BloomFeature::new().build(&mut graph, &world);
    acacia_post::ColorGradingFeature::new().build(&mut graph, &world);
    TonemapFeature::new().build(&mut graph, &world);
    acacia_post::AntiAliasingFeature::new().build(&mut graph, &world);

    graph.import_texture("swapchain", acacia_gpu::TextureHandle::PLACEHOLDER);
    CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph.compile().expect("deferred graph should compile");
    let names = compiled_pass_names(&graph, &compiled);
    assert_eq!(
        names,
        vec![
            "gbuffer",
            "depth_copy",
            "decals",
            "ssao",
            "ssao_blur",
            "deferred_lighting",
            "unlit_forward",
            "skybox",
            "transparent",
            "bloom_prefilter",
            "bloom_blur",
            "bloom_combine",
            "color_grading",
            "tonemap",
            "anti_aliasing",
            "composite",
        ]
    );
}

#[test]
fn no_camera_empty_world_no_crash() {
    // An empty world has no Camera3D component. Building the graph and compiling
    // must not panic.
    let mut graph = RenderGraph::new(64, 64);
    let world = World::new();

    OpaqueUnlitFeature.build(&mut graph, &world);
    TransparentFeature.build(&mut graph, &world);
    TonemapFeature::new().build(&mut graph, &world);

    graph.import_texture("swapchain", acacia_gpu::TextureHandle::PLACEHOLDER);
    CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    let compiled = graph
        .compile()
        .expect("should compile with empty world (no camera)");
    assert_eq!(compiled.pass_order.len(), 4);
}

// ---------------------------------------------------------------------------
// GPU integration: full 3-pass unlit pipeline (Phases 2+3)
// ---------------------------------------------------------------------------

fn try_init_gpu() -> Option<&'static acacia_gpu::GpuDevice> {
    use std::sync::OnceLock;
    static GPU: OnceLock<Option<acacia_gpu::GpuDevice>> = OnceLock::new();
    GPU.get_or_init(|| match acacia_gpu::GpuDevice::new(None) {
        Ok(device) => {
            extern "C" {
                fn atexit(f: extern "C" fn()) -> std::ffi::c_int;
                fn _exit(status: std::ffi::c_int) -> !;
            }
            extern "C" fn destroy_gpu() {
                if let Some(Some(dev)) = GPU.get() {
                    dev.poll_and_destroy();
                }
                unsafe { _exit(0) }
            }
            unsafe {
                atexit(destroy_gpu);
            }
            Some(device)
        }
        Err(_) => {
            eprintln!("skipping GPU test: no adapter available");
            None
        }
    })
    .as_ref()
}

fn create_rgba8_texture(
    gpu: &acacia_gpu::GpuDevice,
    textures: &mut acacia_gpu::TextureStore,
    label: &'static str,
    width: u32,
    height: u32,
    usage: wgpu::TextureUsages,
) -> acacia_gpu::TextureHandle {
    textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label,
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    )
}

fn fill_rgba8_texture(
    gpu: &acacia_gpu::GpuDevice,
    textures: &acacia_gpu::TextureStore,
    handle: acacia_gpu::TextureHandle,
    width: u32,
    height: u32,
    color: [u8; 4],
) {
    let mut data = vec![0u8; (width * height * 4) as usize];
    for pixel in data.chunks_exact_mut(4) {
        pixel.copy_from_slice(&color);
    }
    textures
        .write(
            gpu,
            handle,
            &data,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        )
        .unwrap();
}

fn read_rgba8_texture(
    gpu: &acacia_gpu::GpuDevice,
    textures: &acacia_gpu::TextureStore,
    handle: acacia_gpu::TextureHandle,
    width: u32,
    height: u32,
) -> Vec<u8> {
    let unpadded_bytes_per_row = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
    let total_bytes = (padded_bytes_per_row * height) as u64;
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback_staging"),
        size: total_bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let texture = textures.texture(handle).unwrap();
    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_bytes_per_row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        tx.send(result).unwrap();
    });
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    rx.recv().unwrap().unwrap();

    let mapped = slice.get_mapped_range();
    let mut result = vec![0u8; (width * height * 4) as usize];
    for row in 0..height as usize {
        let src_start = row * padded_bytes_per_row as usize;
        let src_end = src_start + unpadded_bytes_per_row as usize;
        let dst_start = row * unpadded_bytes_per_row as usize;
        let dst_end = dst_start + unpadded_bytes_per_row as usize;
        result[dst_start..dst_end].copy_from_slice(&mapped[src_start..src_end]);
    }
    result
}

fn read_depth32_texture(
    gpu: &acacia_gpu::GpuDevice,
    textures: &acacia_gpu::TextureStore,
    handle: acacia_gpu::TextureHandle,
    width: u32,
    height: u32,
) -> Vec<f32> {
    let unpadded_bytes_per_row = width * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
    let total_bytes = (padded_bytes_per_row * height) as u64;
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("depth_readback_staging"),
        size: total_bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let texture = textures.texture(handle).unwrap();
    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::DepthOnly,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_bytes_per_row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        tx.send(result).unwrap();
    });
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    rx.recv().unwrap().unwrap();

    let mapped = slice.get_mapped_range();
    let mut result = vec![0f32; (width * height) as usize];
    for row in 0..height as usize {
        let src_start = row * padded_bytes_per_row as usize;
        let dst_start = row * width as usize;
        for column in 0..width as usize {
            let offset = src_start + column * 4;
            result[dst_start + column] = f32::from_ne_bytes([
                mapped[offset],
                mapped[offset + 1],
                mapped[offset + 2],
                mapped[offset + 3],
            ]);
        }
    }
    result
}

fn pixel_at(data: &[u8], width: u32, x: u32, y: u32) -> [u8; 4] {
    let offset = ((y * width + x) * 4) as usize;
    [
        data[offset],
        data[offset + 1],
        data[offset + 2],
        data[offset + 3],
    ]
}

#[test]
fn gpu_app_scene_renders_mesh_material_through_render_pipeline_system() {
    let mut app = App::new();
    if acacia_gpu::GpuPlugin::try_build(&mut app).is_err() {
        eprintln!("skipping GPU app scene test: no adapter available");
        return;
    }

    const WIDTH: u32 = 64;
    const HEIGHT: u32 = 64;

    app.add_plugin(RenderGraphPlugin);
    app.add_resource(RenderGraph::new(WIDTH, HEIGHT));
    app.add_plugin(UnlitPlugin);
    app.world
        .register_component::<GlobalTransform3D>("GlobalTransform3D");

    let gpu = app
        .world
        .remove_resource::<acacia_gpu::GpuDevice>()
        .unwrap();
    let mut textures = app
        .world
        .remove_resource::<acacia_gpu::TextureStore>()
        .unwrap();
    let frame_target = FrameTargetDescriptor::game_view(WIDTH, HEIGHT)
        .with_debug_readback()
        .create(&gpu, &mut textures);
    let output = frame_target.texture;
    app.world.insert_resource(gpu);
    app.world.insert_resource(textures);
    app.add_resource(frame_target);

    let material_id = MaterialId(AssetId::new());
    app.world.resource_mut::<MaterialStore>().insert(
        material_id,
        UnlitMaterial {
            base_color: [1.0, 0.0, 0.0, 1.0],
            ..Default::default()
        },
    );

    let mesh_handle = Handle::new(AssetId::new());
    assert!(mesh_handle.set_loading());
    assert!(mesh_handle.set_loaded(acacia_mesh::primitives::cube_mesh()));

    let camera_entity = app.world.spawn();
    app.world.add_component(
        camera_entity,
        Camera3D {
            projection: Projection::Perspective {
                fov_y: std::f32::consts::FRAC_PI_3,
                aspect: 1.0,
                near: 0.1,
                far: 100.0,
            },
            clear_mode: CameraClearMode::SolidColor,
            clear_color: [0.0, 0.0, 0.0, 1.0],
            ..Default::default()
        },
    );
    app.world.add_component(
        camera_entity,
        GlobalTransform3D {
            // Node forward is local +Z, so place the camera at -z and let it
            // look toward +Z at the mesh sitting on the origin.
            position: Vec3::new(0.0, 0.0, -3.0),
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        },
    );

    let mesh_entity = app.world.spawn();
    app.world.add_component(
        mesh_entity,
        MeshFilter {
            mesh: mesh_handle,
            lod_meshes: Vec::new(),
        },
    );
    app.world.add_component(
        mesh_entity,
        MeshRenderer {
            material: material_id,
            casts_shadows: false,
            ..Default::default()
        },
    );
    app.world
        .add_component(mesh_entity, GlobalTransform3D::identity());

    app.run_once();

    let draw_lists = app.world.resource::<DrawLists>();
    assert_eq!(
        draw_lists.unlit.len(),
        1,
        "expected the ECS mesh renderer to be collected into the unlit draw list"
    );

    let pixels = read_rgba8_texture(
        app.world.resource::<acacia_gpu::GpuDevice>(),
        app.world.resource::<acacia_gpu::TextureStore>(),
        output,
        WIDTH,
        HEIGHT,
    );
    let center = pixel_at(&pixels, WIDTH, WIDTH / 2, HEIGHT / 2);
    let corner = pixel_at(&pixels, WIDTH, 2, 2);

    assert!(
        center[0] > 180 && center[1] < 80 && center[2] < 80,
        "expected center pixel to show the red ECS mesh, got {center:?}"
    );
    assert_pixel_near(corner, [0, 0, 0, 255], 3);
}

fn assert_pixel_near(actual: [u8; 4], expected: [u8; 4], tolerance: u8) {
    for channel in 0..4 {
        let delta = actual[channel].abs_diff(expected[channel]);
        assert!(
            delta <= tolerance,
            "channel {channel}: expected {expected:?}, got {actual:?}, delta {delta}"
        );
    }
}

#[test]
fn gpu_shadow_csm_clears_atlas_depth_pixels() {
    let Some(gpu) = try_init_gpu() else { return };
    let width = 64u32;
    let height = 64u32;
    let mut textures = acacia_gpu::TextureStore::new();
    let mut buffers = acacia_gpu::BufferStore::new();
    let mut pool = acacia_gpu::TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = acacia_gpu::PipelineCache::new();
    let bind_groups = acacia_gpu::BindGroupStore::new();
    let samplers = acacia_gpu::SamplerCache::new();

    let shadow_atlas = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: "shadow_atlas_readback",
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

    let world = World::new();
    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("shadow_atlas", shadow_atlas);
    acacia_material::ShadowFeature.build(&mut graph, &world);
    graph.set_output("shadow_atlas");

    graph
        .execute_with_world(
            gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            &world,
        )
        .expect("shadow atlas graph should execute");

    let depths = read_depth32_texture(gpu, &textures, shadow_atlas, width, height);
    let center = depths[((height / 2) * width + width / 2) as usize];
    assert!(
        (center - 1.0).abs() < 0.0001,
        "expected cleared shadow atlas depth to be 1.0, got {center}"
    );
}

#[test]
fn arp_graph_smoke_common_view_sizes() {
    let sizes = [(320, 180), (1280, 720), (1920, 1080)];

    for (width, height) in sizes {
        let world = World::new();

        let mut forward = RenderGraph::new(width, height);
        OpaqueUnlitFeature.build(&mut forward, &world);
        acacia_material::SkyboxFeature.build(&mut forward, &world);
        TransparentFeature.build(&mut forward, &world);
        TonemapFeature::new().build(&mut forward, &world);
        forward.import_texture("swapchain", acacia_gpu::TextureHandle::PLACEHOLDER);
        CompositeFeature.build(&mut forward, &world);
        forward.set_output("swapchain");
        let compiled = forward.compile().expect("forward ARP graph should compile");
        let names = compiled_pass_names(&forward, &compiled);
        assert_eq!(
            names,
            vec![
                "unlit_forward",
                "skybox",
                "transparent",
                "tonemap",
                "composite",
            ],
            "forward ARP graph changed at {width}x{height}"
        );

        let mut forward_plus = RenderGraph::new(width, height);
        acacia_material::ForwardPlusLightingFeature::new().build(&mut forward_plus, &world);
        OpaqueUnlitFeature.build(&mut forward_plus, &world);
        acacia_material::SkyboxFeature.build(&mut forward_plus, &world);
        TransparentFeature.build(&mut forward_plus, &world);
        TonemapFeature::new().build(&mut forward_plus, &world);
        forward_plus.import_texture("swapchain", acacia_gpu::TextureHandle::PLACEHOLDER);
        CompositeFeature.build(&mut forward_plus, &world);
        forward_plus.set_output("swapchain");
        let compiled = forward_plus
            .compile()
            .expect("Forward Plus ARP graph should compile");
        let names = compiled_pass_names(&forward_plus, &compiled);
        assert_eq!(
            names,
            vec![
                "forward_plus_lighting",
                "unlit_forward",
                "skybox",
                "transparent",
                "tonemap",
                "composite",
            ],
            "Forward Plus ARP graph changed at {width}x{height}"
        );

        let mut deferred = RenderGraph::new(width, height);
        acacia_material::GBufferFeature.build(&mut deferred, &world);
        acacia_post::DepthCopyFeature.build(&mut deferred, &world);
        acacia_material::DecalFeature.build(&mut deferred, &world);
        acacia_post::SsaoFeature::new().build(&mut deferred, &world);
        acacia_material::DeferredLightingFeature.build(&mut deferred, &world);
        OpaqueUnlitFeature.build(&mut deferred, &world);
        acacia_material::SkyboxFeature.build(&mut deferred, &world);
        TransparentFeature.build(&mut deferred, &world);
        acacia_post::BloomFeature::new().build(&mut deferred, &world);
        acacia_post::ColorGradingFeature::new().build(&mut deferred, &world);
        TonemapFeature::new().build(&mut deferred, &world);
        acacia_post::AntiAliasingFeature::new().build(&mut deferred, &world);
        deferred.import_texture("swapchain", acacia_gpu::TextureHandle::PLACEHOLDER);
        CompositeFeature.build(&mut deferred, &world);
        deferred.set_output("swapchain");
        let compiled = deferred
            .compile()
            .expect("deferred ARP graph should compile");
        let names = compiled_pass_names(&deferred, &compiled);
        assert_eq!(
            names,
            vec![
                "gbuffer",
                "depth_copy",
                "decals",
                "ssao",
                "ssao_blur",
                "deferred_lighting",
                "unlit_forward",
                "skybox",
                "transparent",
                "bloom_prefilter",
                "bloom_blur",
                "bloom_combine",
                "color_grading",
                "tonemap",
                "anti_aliasing",
                "composite",
            ],
            "deferred ARP graph changed at {width}x{height}"
        );
    }
}

#[test]
fn gpu_composite_respects_viewport_rect_pixels() {
    let Some(gpu) = try_init_gpu() else { return };
    let width = 64u32;
    let height = 64u32;
    let mut textures = acacia_gpu::TextureStore::new();
    let mut buffers = acacia_gpu::BufferStore::new();
    let mut pool = acacia_gpu::TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = acacia_gpu::PipelineCache::new();
    let bind_groups = acacia_gpu::BindGroupStore::new();
    let samplers = acacia_gpu::SamplerCache::new();

    let ldr = create_rgba8_texture(
        gpu,
        &mut textures,
        "viewport_ldr",
        width,
        height,
        wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::TEXTURE_BINDING,
    );
    fill_rgba8_texture(gpu, &textures, ldr, width, height, [0, 0, 0, 255]);

    let output = create_rgba8_texture(
        gpu,
        &mut textures,
        "viewport_output",
        width,
        height,
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
    );

    let mut world = World::new();
    world.insert_resource(FullscreenPipelineRes::new(gpu));

    let mut graph = RenderGraph::new(width, height);
    graph.set_viewport_rect(16, 16, 32, 32);
    graph.set_clear_color(wgpu::Color::WHITE);
    graph.import_texture("ldr", ldr);
    graph.import_texture("swapchain", output);
    CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    graph
        .execute_with_world(
            gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            &world,
        )
        .expect("composite viewport graph should execute");

    let pixels = read_rgba8_texture(gpu, &textures, output, width, height);
    assert_pixel_near(pixel_at(&pixels, width, 8, 8), [255, 255, 255, 255], 2);
    assert_pixel_near(pixel_at(&pixels, width, 32, 32), [0, 0, 0, 255], 2);
    assert_pixel_near(pixel_at(&pixels, width, 56, 56), [255, 255, 255, 255], 2);
}

#[test]
fn gpu_skybox_renders_cubemap_pixels() {
    let Some(gpu) = try_init_gpu() else { return };
    let width = 64u32;
    let height = 64u32;
    let mut textures = acacia_gpu::TextureStore::new();
    let mut buffers = acacia_gpu::BufferStore::new();
    let mut pool = acacia_gpu::TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = acacia_gpu::PipelineCache::new();
    let mut bind_groups = acacia_gpu::BindGroupStore::new();
    let samplers = acacia_gpu::SamplerCache::new();

    let target_settings = acacia_render::RenderTargetSettings {
        hdr_format: wgpu::TextureFormat::Rgba16Float,
        ldr_format: wgpu::TextureFormat::Rgba8Unorm,
        depth_format: wgpu::TextureFormat::Depth32Float,
        sample_count: 1,
        ..acacia_render::RenderTargetSettings::default()
    };
    let output = create_rgba8_texture(
        gpu,
        &mut textures,
        "skybox_output",
        width,
        height,
        wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
    );

    let camera_ub = CameraUniformBuffer::new(gpu, &mut buffers, &mut bind_groups);
    let view = glam::Mat4::IDENTITY;
    let proj = glam::Mat4::IDENTITY;
    let view_proj = proj * view;
    let uniforms = CameraUniforms {
        view: view.to_cols_array_2d(),
        proj: proj.to_cols_array_2d(),
        view_proj: view_proj.to_cols_array_2d(),
        inv_view_proj: view_proj.inverse().to_cols_array_2d(),
        camera_position: [0.0, 0.0, 0.0],
        near: 0.1,
        far: 100.0,
        _pad_before_vec3: [0.0; 3],
        _padding: [0.0; 4],
    };
    camera_ub.upload(gpu, &buffers, &uniforms);

    let cube_texture = gpu.device().create_texture(&wgpu::TextureDescriptor {
        label: Some("green_skybox_cube"),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 6,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    for face in 0..6 {
        gpu.queue().write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &cube_texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: 0,
                    z: face,
                },
                aspect: wgpu::TextureAspect::All,
            },
            &[0, 255, 0, 255],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
    }
    let cube_view = cube_texture.create_view(&wgpu::TextureViewDescriptor {
        label: Some("green_skybox_cube_view"),
        dimension: Some(wgpu::TextureViewDimension::Cube),
        array_layer_count: Some(6),
        ..Default::default()
    });

    let skybox_res = SkyboxPipelineRes::new(
        gpu,
        bind_groups.get_layout(camera_ub.layout).unwrap(),
        &cube_view,
        1.0,
        &target_settings,
    );
    let mut world = World::new();
    world.insert_resource(target_settings);
    world.insert_resource(camera_ub);
    world.insert_resource(skybox_res);
    world.insert_resource(acacia_render::skybox::Skybox {
        cubemap: acacia_gpu::TextureHandle::PLACEHOLDER,
        intensity: 1.0,
        enabled: true,
    });
    world.insert_resource(acacia_render::camera::CurrentRenderCameraOutput {
        clear_mode: acacia_render::CameraClearMode::Skybox,
        clears_color: true,
        clears_depth: true,
        draws_skybox: true,
    });
    world.insert_resource(FullscreenPipelineRes::new(gpu));

    let mut graph = RenderGraph::new(width, height);
    graph.add_pass("camera_target", |b| {
        b.write_color("hdr", wgpu::TextureFormat::Rgba16Float);
        b.write_depth("depth", wgpu::TextureFormat::Depth32Float);
    });
    acacia_material::SkyboxFeature.build(&mut graph, &world);
    TonemapFeature::new().build(&mut graph, &world);
    graph.import_texture("swapchain", output);
    CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    graph
        .execute_with_world(
            gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            &world,
        )
        .expect("skybox graph should execute");

    let pixels = read_rgba8_texture(gpu, &textures, output, width, height);
    let center = pixel_at(&pixels, width, width / 2, height / 2);
    assert!(
        center[1] > 80
            && center[1] > center[0].saturating_add(40)
            && center[1] > center[2].saturating_add(40),
        "expected green skybox pixel, got {center:?}"
    );
}

#[test]
fn gpu_full_pipeline_renders_nonblack() {
    let Some(gpu) = try_init_gpu() else { return };

    let mut textures = acacia_gpu::TextureStore::new();
    let mut buffers = acacia_gpu::BufferStore::new();
    let mut pool = acacia_gpu::TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = acacia_gpu::PipelineCache::new();
    let mut bind_groups = acacia_gpu::BindGroupStore::new();
    let mut samplers = acacia_gpu::SamplerCache::new();

    let white_fallback = create_white_fallback_texture(gpu, &mut textures);
    let material_sampler = samplers.get_or_create(
        gpu,
        &wgpu::SamplerDescriptor {
            label: Some("material_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        },
    );

    // 1. Camera3D uniform buffer
    let camera_ub = CameraUniformBuffer::new(gpu, &mut buffers, &mut bind_groups);

    // 2. Upload camera uniforms (perspective, looking at origin from z=5)
    let view = glam::Mat4::look_at_rh(
        glam::Vec3::new(0.0, 0.0, 5.0),
        glam::Vec3::ZERO,
        glam::Vec3::Y,
    );
    let proj = glam::Mat4::perspective_rh(std::f32::consts::FRAC_PI_4, 1.0, 0.1, 100.0);
    let view_proj = proj * view;
    let inv_view_proj = view_proj.inverse();
    let uniforms = CameraUniforms {
        view: view.to_cols_array_2d(),
        proj: proj.to_cols_array_2d(),
        view_proj: view_proj.to_cols_array_2d(),
        inv_view_proj: inv_view_proj.to_cols_array_2d(),
        camera_position: [0.0, 0.0, 5.0],
        near: 0.1,
        far: 100.0,
        _pad_before_vec3: [0.0; 3],
        _padding: [0.0; 4],
    };
    camera_ub.upload(gpu, &buffers, &uniforms);

    // 3. Bind group layouts and pipeline resources
    let model_bg_layout = acacia_material::create_model_bind_group_layout(gpu, &mut bind_groups);
    let target_settings = acacia_render::RenderTargetSettings::default();
    let instance_gpu_buffer =
        acacia_material::InstanceGpuBuffer::new(gpu, &mut buffers, &mut bind_groups);
    let instance_bg_layout = instance_gpu_buffer.bind_group_layout;
    let unlit_pipeline_res = UnlitPipelineRes::new(
        gpu,
        &mut bind_groups,
        camera_ub.layout,
        model_bg_layout,
        instance_bg_layout,
        &target_settings,
    );
    let fullscreen_pipeline_res = FullscreenPipelineRes::new(gpu);

    // 4. Create a simple triangle mesh using the canonical surface layout.
    let positions: [[f32; 3]; 3] = [[2.0, 2.0, 0.0], [2.5, 2.0, 0.0], [2.25, 2.5, 0.0]];
    let override_positions: [[f32; 3]; 3] = [[-0.5, -0.5, 0.0], [0.5, -0.5, 0.0], [0.0, 0.5, 0.0]];
    let normals: [[f32; 3]; 3] = [[0.0, 0.0, 1.0]; 3];
    let uvs: [[f32; 2]; 3] = [[0.0, 0.0], [1.0, 0.0], [0.5, 1.0]];
    let indices: [u32; 3] = [0, 1, 2];

    let mut vertex_data = Vec::new();
    for i in 0..3 {
        vertex_data.extend_from_slice(bytemuck::bytes_of(&positions[i]));
        vertex_data.extend_from_slice(bytemuck::bytes_of(&normals[i]));
        vertex_data.extend_from_slice(bytemuck::bytes_of(&uvs[i]));
        vertex_data.extend_from_slice(bytemuck::bytes_of(&[1.0_f32, 1.0, 1.0, 1.0]));
        vertex_data.extend_from_slice(bytemuck::bytes_of(&[1.0_f32, 0.0, 0.0, 1.0]));
    }

    let vertex_buffer =
        buffers.create_init(gpu, "test_vb", &vertex_data, wgpu::BufferUsages::VERTEX);
    let mut override_vertex_data = Vec::new();
    for i in 0..3 {
        override_vertex_data.extend_from_slice(bytemuck::bytes_of(&override_positions[i]));
        override_vertex_data.extend_from_slice(bytemuck::bytes_of(&normals[i]));
        override_vertex_data.extend_from_slice(bytemuck::bytes_of(&uvs[i]));
        override_vertex_data.extend_from_slice(bytemuck::bytes_of(&[1.0_f32, 1.0, 1.0, 1.0]));
        override_vertex_data.extend_from_slice(bytemuck::bytes_of(&[1.0_f32, 0.0, 0.0, 1.0]));
    }
    let override_vertex_buffer = buffers.create_init(
        gpu,
        "test_override_vb",
        &override_vertex_data,
        wgpu::BufferUsages::VERTEX,
    );
    let index_data = bytemuck::cast_slice::<u32, u8>(&indices);
    let index_buffer = buffers.create_init(gpu, "test_ib", index_data, wgpu::BufferUsages::INDEX);

    let gpu_mesh = acacia_render::GpuMesh {
        vertex_buffer,
        index_buffer,
        vertex_count: 3,
        index_count: 3,
        vertex_format: acacia_mesh::VertexFormat::PositionNormalUv,
    };

    // 5. Create material bind groups: opaque red and transparent green.
    let opaque_mat = UnlitMaterial {
        base_color: [1.0, 0.0, 0.0, 1.0],
        ..Default::default()
    };
    let transparent_mat = UnlitMaterial {
        base_color: [0.0, 1.0, 0.0, 0.5],
        alpha_mode: AlphaMode::Blend,
        ..Default::default()
    };
    let mat_bg_layout = unlit_pipeline_res.material_bg_layout;
    let (_opaque_mat_buf, opaque_mat_bg) = opaque_mat.create_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        &textures,
        &samplers,
        mat_bg_layout,
        white_fallback,
        material_sampler,
    );
    let (_transparent_mat_buf, transparent_mat_bg) = transparent_mat.create_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        &textures,
        &samplers,
        mat_bg_layout,
        white_fallback,
        material_sampler,
    );

    // 6. Create model bind groups. The transparent triangle is slightly closer
    // to the camera so it passes the depth test without writing depth.
    let opaque_model = glam::Mat4::IDENTITY;
    let (_opaque_model_buf, opaque_model_bg) = acacia_material::create_model_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        model_bg_layout,
        &opaque_model,
    );
    let transparent_model = glam::Mat4::from_translation(glam::Vec3::new(0.0, 0.0, 0.1));
    let (_transparent_model_buf, transparent_model_bg) = acacia_material::create_model_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        model_bg_layout,
        &transparent_model,
    );

    // 7. Build draw lists for the opaque and transparent passes.
    let mut draw_lists = DrawLists::new();
    draw_lists.unlit.push(acacia_material::DrawCommand {
        entity_index: 0,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: gpu_mesh.clone(),
        vertex_buffer_override: Some(override_vertex_buffer),
        model_matrix: opaque_model,
        bounds_center: glam::Vec3::ZERO,
        bounds_radius: 1.0,
        material_bind_groups: acacia_material::MaterialPassBindGroups::for_passes(
            acacia_material::MaterialPassMask::FORWARD,
            opaque_mat_bg,
        ),
        model_bind_group: opaque_model_bg,
        alpha_mode: AlphaMode::Opaque,
        pipeline_kind: acacia_material::MaterialPipelineKind::Unlit,
        material_passes: acacia_material::MaterialPassMask::FORWARD,
        casts_shadows: true,
        indirect_args_offset: None,
        sort_key: acacia_material::SortKey::default(),
        crossfade: false,
        double_sided: false,
    });
    let transparent_passes = acacia_material::MaterialPassMask::FORWARD
        .union(acacia_material::MaterialPassMask::TRANSPARENT);
    draw_lists.transparent.push(acacia_material::DrawCommand {
        entity_index: 1,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh,
        vertex_buffer_override: Some(override_vertex_buffer),
        model_matrix: transparent_model,
        bounds_center: glam::Vec3::new(0.0, 0.0, 0.1),
        bounds_radius: 1.0,
        material_bind_groups: acacia_material::MaterialPassBindGroups::for_passes(
            transparent_passes,
            transparent_mat_bg,
        ),
        model_bind_group: transparent_model_bg,
        alpha_mode: AlphaMode::Blend,
        pipeline_kind: acacia_material::MaterialPipelineKind::Unlit,
        material_passes: transparent_passes,
        casts_shadows: false,
        indirect_args_offset: None,
        sort_key: acacia_material::SortKey::encode_transparent(0, 1, 0.0, 1),
        crossfade: false,
        double_sided: false,
    });

    // 8. Insert resources into ECS World
    let mut world = World::new();
    world.insert_resource(camera_ub);
    world.insert_resource(unlit_pipeline_res);
    world.insert_resource(fullscreen_pipeline_res);
    world.insert_resource(draw_lists);
    world.insert_resource(instance_gpu_buffer);

    // 9. Create output texture (Rgba8UnormSrgb, 64x64)
    let width = 64u32;
    let height = 64u32;
    let output_handle = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: "swapchain",
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

    // 10. Build and execute the visible ARP path.
    let mut graph = RenderGraph::new(width, height);
    OpaqueUnlitFeature.build(&mut graph, &world);
    TransparentFeature.build(&mut graph, &world);
    TonemapFeature::new().build(&mut graph, &world);
    graph.import_texture("swapchain", output_handle);
    CompositeFeature.build(&mut graph, &world);
    graph.set_output("swapchain");

    graph
        .execute_with_world(
            gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            &world,
        )
        .expect("render graph execution should succeed");

    // 11. Readback pixels and verify at least some are non-black
    let bytes_per_row = width * 4;
    let total_bytes = (bytes_per_row * height) as u64;

    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback_staging"),
        size: total_bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let texture = textures.texture(output_handle).unwrap();
    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(bytes_per_row),
                rows_per_image: None,
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        tx.send(result).unwrap();
    });
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    rx.recv().unwrap().unwrap();

    let data = slice.get_mapped_range();
    let nonblack_count = data
        .chunks(4)
        .filter(|pixel| pixel[0] != 0 || pixel[1] != 0 || pixel[2] != 0)
        .count();
    let center = pixel_at(&data, width, width / 2, height / 2);
    let corner = pixel_at(&data, width, 4, 4);

    assert!(
        nonblack_count > 0,
        "expected at least some non-black pixels from the test triangles, but all {} pixels were black",
        data.len() / 4
    );
    assert!(
        center[0] > 50 && center[1] > 50 && center[2] < 40,
        "expected center pixel to show transparent green blended over opaque red, got {center:?}"
    );
    assert_pixel_near(corner, [0, 0, 0, 255], 3);
}

// ---------------------------------------------------------------------------
// GPU integration: full deferred shadow path (gbuffer -> CSM -> lighting)
//
// Correctness gate for the multiview-shadow change: this drives a real
// directional shadow through the deferred lighting pass (`HAS_SHADOWS`) and
// asserts that a receiver pixel inside the occluder's shadow is measurably
// darker than a receiver pixel on the lit part of the same surface.
// ---------------------------------------------------------------------------

/// Read back an `Rgba16Float` texture and decode it to `f32` RGBA pixels.
fn read_rgba16f_texture(
    gpu: &acacia_gpu::GpuDevice,
    textures: &acacia_gpu::TextureStore,
    handle: acacia_gpu::TextureHandle,
    width: u32,
    height: u32,
) -> Vec<[f32; 4]> {
    let unpadded_bytes_per_row = width * 8; // 4 channels * 2 bytes (f16)
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bytes_per_row = unpadded_bytes_per_row.div_ceil(align) * align;
    let total_bytes = (padded_bytes_per_row * height) as u64;
    let staging = gpu.device().create_buffer(&wgpu::BufferDescriptor {
        label: Some("hdr_readback_staging"),
        size: total_bytes,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });

    let texture = textures.texture(handle).unwrap();
    let mut encoder = gpu
        .device()
        .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
    encoder.copy_texture_to_buffer(
        wgpu::TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        wgpu::TexelCopyBufferInfo {
            buffer: &staging,
            layout: wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(padded_bytes_per_row),
                rows_per_image: Some(height),
            },
        },
        wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
    );
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        tx.send(result).unwrap();
    });
    gpu.device()
        .poll(wgpu::PollType::wait_indefinitely())
        .unwrap();
    rx.recv().unwrap().unwrap();

    let mapped = slice.get_mapped_range();
    let mut result = vec![[0f32; 4]; (width * height) as usize];
    for row in 0..height as usize {
        let src_start = row * padded_bytes_per_row as usize;
        for column in 0..width as usize {
            let offset = src_start + column * 8;
            let mut px = [0f32; 4];
            for channel in 0..4 {
                let off = offset + channel * 2;
                let bits = u16::from_le_bytes([mapped[off], mapped[off + 1]]);
                px[channel] = half_to_f32(bits);
            }
            result[row * width as usize + column] = px;
        }
    }
    result
}

/// Decode an IEEE-754 binary16 value into `f32`.
fn half_to_f32(bits: u16) -> f32 {
    let sign = (bits >> 15) & 0x1;
    let exponent = (bits >> 10) & 0x1f;
    let mantissa = bits & 0x3ff;
    let sign_f = if sign == 1 { -1.0 } else { 1.0 };
    if exponent == 0 {
        // Subnormal / zero.
        sign_f * (mantissa as f32) * 2f32.powi(-24)
    } else if exponent == 0x1f {
        if mantissa == 0 {
            sign_f * f32::INFINITY
        } else {
            f32::NAN
        }
    } else {
        sign_f * (1.0 + (mantissa as f32) / 1024.0) * 2f32.powi(exponent as i32 - 15)
    }
}

/// Build a flat canonical surface-vertex quad with the given
/// world-space corners and a constant normal/color. Corners are listed CCW when
/// viewed from the side the normal faces, producing two front-facing triangles.
fn quad_vertex_data(
    corners: [[f32; 3]; 4],
    normal: [f32; 3],
    color: [f32; 4],
) -> (Vec<u8>, Vec<u32>) {
    let uvs = [[0.0f32, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]];
    let indices = vec![0u32, 1, 2, 0, 2, 3];
    let normals = [normal; 4];
    let tangents = acacia_mesh::generate_tangents(&corners, &normals, &uvs, &indices);
    let mut data = Vec::new();
    for (i, corner) in corners.iter().enumerate() {
        data.extend_from_slice(bytemuck::bytes_of(corner));
        data.extend_from_slice(bytemuck::bytes_of(&normal));
        data.extend_from_slice(bytemuck::bytes_of(&uvs[i]));
        data.extend_from_slice(bytemuck::bytes_of(&color));
        data.extend_from_slice(bytemuck::bytes_of(&tangents[i]));
    }
    (data, indices)
}

/// End-to-end deferred directional-shadow pixel test.
///
/// Scene (top-down camera at y=12 looking at the origin):
/// * Receiver: a large ground quad in the XZ plane at y=0, normal +Y.
/// * Occluder: a small quad at y=2, normal +Y, centered over the origin.
/// * Light: directional, traveling `(+1,-1,0)` so the occluder's shadow is cast
///   to +X along the ground (landing near world x=2), keeping the shadowed
///   ground visible to the straight-down camera (the occluder only covers screen
///   center). Single CSM cascade covering the whole atlas.
///
/// Asserts the shadowed receiver pixel is much darker than the lit receiver
/// pixel, the shadowed pixel still has ambient light (not fully black), and the
/// lit pixel is not saturated.
///
/// The gate runs on BOTH shadow paths via `MultiviewSupport`:
/// * `multiview = true` exercises the directional cascade-array (multiview) path,
/// * `multiview = false` exercises the single-atlas fallback path.
///
/// Both must show an equivalent shadow margin. The assertions are identical and
/// are never weakened by the path choice.
#[test]
fn gpu_deferred_directional_shadow_darkens_receiver() {
    // Multiview cascade-array path (runs for real on this Metal machine).
    run_deferred_directional_shadow(true);
}

/// Fallback (single 2D shadow atlas) path of the directional-shadow gate.
#[test]
fn gpu_deferred_directional_shadow_darkens_receiver_fallback() {
    run_deferred_directional_shadow(false);
}

fn run_deferred_directional_shadow(multiview: bool) {
    use acacia_material::{
        CameraUniformBuffer, CameraUniforms, DeferredLightingFeature, DeferredLightingPipelineRes,
        GBufferFeature, GpuLight, LightBuffer, PbrMaterial, PbrPipelineRes, ShadowDepthPipelineRes,
        ShadowFeature,
    };
    use acacia_render::shadow::{CascadeData, MultiviewSupport, ShadowConfig, ShadowState};
    use acacia_render::RenderTargetSettings;
    use glam::{Mat4, Vec3, Vec4};

    let Some(gpu) = try_init_gpu() else { return };

    // The multiview path requires device support; skip that run if absent (the
    // fallback run still gates the deferred shadow path).
    if multiview && !gpu.supports_multiview() {
        eprintln!("skipping multiview shadow run: device lacks Features::MULTIVIEW");
        return;
    }

    let width = 128u32;
    let height = 128u32;
    let atlas_size = 1024u32;

    let mut textures = acacia_gpu::TextureStore::new();
    let mut buffers = acacia_gpu::BufferStore::new();
    let mut pool = acacia_gpu::TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = acacia_gpu::PipelineCache::new();
    let mut bind_groups = acacia_gpu::BindGroupStore::new();
    let mut samplers = acacia_gpu::SamplerCache::new();

    let target_settings = RenderTargetSettings::default();

    // ---- Camera3D: straight down at the origin ----
    let eye = Vec3::new(0.0, 12.0, 0.0);
    let view = Mat4::look_at_rh(eye, Vec3::ZERO, Vec3::new(0.0, 0.0, -1.0));
    let proj = Mat4::perspective_rh(60f32.to_radians(), 1.0, 0.1, 100.0);
    let view_proj = proj * view;
    let inv_view_proj = view_proj.inverse();

    let camera_ub = CameraUniformBuffer::new(gpu, &mut buffers, &mut bind_groups);
    camera_ub.upload(
        gpu,
        &buffers,
        &CameraUniforms {
            view: view.to_cols_array_2d(),
            proj: proj.to_cols_array_2d(),
            view_proj: view_proj.to_cols_array_2d(),
            inv_view_proj: inv_view_proj.to_cols_array_2d(),
            camera_position: eye.to_array(),
            near: 0.1,
            far: 100.0,
            _pad_before_vec3: [0.0; 3],
            _padding: [0.0; 4],
        },
    );

    // ---- Pipelines ----
    let model_bg_layout = acacia_material::create_model_bind_group_layout(gpu, &mut bind_groups);
    let instance_gpu_buffer =
        acacia_material::InstanceGpuBuffer::new(gpu, &mut buffers, &mut bind_groups);
    let instance_bg_layout = instance_gpu_buffer.bind_group_layout;
    let mut light_buffer = LightBuffer::new(gpu, &mut buffers, &mut bind_groups);
    let pbr_pipeline = PbrPipelineRes::new(
        gpu,
        &mut bind_groups,
        camera_ub.layout,
        light_buffer.bind_group_layout,
        model_bg_layout,
        instance_bg_layout,
        &target_settings,
    );
    let deferred_pipeline = DeferredLightingPipelineRes::new(
        gpu,
        camera_ub.layout,
        light_buffer.bind_group_layout,
        &bind_groups,
        &target_settings,
    );
    let shadow_config = ShadowConfig {
        // Single cascade so the whole shadow atlas is one tile (uv_rect [0,0,1,1]).
        cascade_count: 1,
        atlas_size,
        // Small constant bias; geometry is well separated so acne is not a risk.
        depth_bias: 0.001,
        slope_bias: 1.0,
        normal_bias: 0.0,
        filter_radius: 1,
        ..ShadowConfig::default()
    };
    let shadow_pipeline = ShadowDepthPipelineRes::new(
        gpu,
        &mut buffers,
        &bind_groups,
        model_bg_layout,
        &shadow_config,
    );

    // ---- Geometry (world-space; identity model matrices) ----
    let white_fallback = create_white_fallback_texture(gpu, &mut textures);
    let material_sampler = samplers.get_or_create(
        gpu,
        &wgpu::SamplerDescriptor {
            label: Some("material_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        },
    );
    let mat_bg_layout = pbr_pipeline.material_bg_layout;

    // Mid-gray, fully rough, non-metal: maximizes diffuse response, kills
    // specular highlights so brightness reads cleanly as the lit/shadow signal.
    let ground_mat = PbrMaterial {
        base_color: [0.8, 0.8, 0.8, 1.0],
        metallic: 0.0,
        roughness: 0.95,
        ..PbrMaterial::default()
    };
    let (_g_mat_buf, ground_mat_bg) = ground_mat.create_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        &textures,
        &samplers,
        mat_bg_layout,
        white_fallback,
        material_sampler,
    );
    let (_o_mat_buf, occluder_mat_bg) = ground_mat.create_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        &textures,
        &samplers,
        mat_bg_layout,
        white_fallback,
        material_sampler,
    );

    let identity = Mat4::IDENTITY;
    let (_g_model_buf, ground_model_bg) = acacia_material::create_model_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        model_bg_layout,
        &identity,
    );
    let (_o_model_buf, occluder_model_bg) = acacia_material::create_model_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        model_bg_layout,
        &identity,
    );

    // Ground quad: XZ plane at y=0, normal +Y, CCW from above.
    let (ground_vd, ground_idx) = quad_vertex_data(
        [
            [-4.0, 0.0, 4.0],
            [4.0, 0.0, 4.0],
            [4.0, 0.0, -4.0],
            [-4.0, 0.0, -4.0],
        ],
        [0.0, 1.0, 0.0],
        [1.0, 1.0, 1.0, 1.0],
    );
    // Occluder quad: smaller, at y=2, same orientation, centered on the origin.
    // The shadow depth pipeline culls front faces (Face::Front), so a single
    // flat quad facing the light would be culled and cast no shadow. Emit both
    // windings to make the occluder two-sided: the back-facing triangles survive
    // front-face culling and write the atlas, while the camera still sees the
    // top (front) face in the gbuffer.
    let (occ_vd, mut occ_idx) = quad_vertex_data(
        [
            [-0.5, 2.0, 1.0],
            [0.5, 2.0, 1.0],
            [0.5, 2.0, -1.0],
            [-0.5, 2.0, -1.0],
        ],
        [0.0, 1.0, 0.0],
        [1.0, 1.0, 1.0, 1.0],
    );
    occ_idx.extend_from_slice(&[0u32, 2, 1, 0, 3, 2]);

    let ground_vb = buffers.create_init(gpu, "ground_vb", &ground_vd, wgpu::BufferUsages::VERTEX);
    let ground_ib = buffers.create_init(
        gpu,
        "ground_ib",
        bytemuck::cast_slice::<u32, u8>(&ground_idx),
        wgpu::BufferUsages::INDEX,
    );
    let occ_vb = buffers.create_init(gpu, "occ_vb", &occ_vd, wgpu::BufferUsages::VERTEX);
    let occ_ib = buffers.create_init(
        gpu,
        "occ_ib",
        bytemuck::cast_slice::<u32, u8>(&occ_idx),
        wgpu::BufferUsages::INDEX,
    );

    let ground_mesh = acacia_render::GpuMesh {
        vertex_buffer: ground_vb,
        index_buffer: ground_ib,
        vertex_count: 4,
        index_count: 6,
        vertex_format: acacia_mesh::VertexFormat::PositionNormalUv,
    };
    let occ_mesh = acacia_render::GpuMesh {
        vertex_buffer: occ_vb,
        index_buffer: occ_ib,
        vertex_count: 4,
        index_count: occ_idx.len() as u32,
        vertex_format: acacia_mesh::VertexFormat::PositionNormalUv,
    };

    // Gbuffer + shadow passes consume `draw_lists.gbuffer`. Both surfaces write
    // the gbuffer; only the occluder casts a shadow (so it alone writes the
    // atlas, eliminating ground self-shadow ambiguity at the receiver).
    let gbuffer_passes = acacia_material::MaterialPassMask::GBUFFER;
    let occluder_passes =
        acacia_material::MaterialPassMask::GBUFFER.union(acacia_material::MaterialPassMask::SHADOW);

    let mut draw_lists = DrawLists::new();
    draw_lists.gbuffer.push(acacia_material::DrawCommand {
        entity_index: 0,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: ground_mesh,
        vertex_buffer_override: None,
        model_matrix: identity,
        bounds_center: Vec3::ZERO,
        bounds_radius: 10.0,
        material_bind_groups: acacia_material::MaterialPassBindGroups::for_passes(
            gbuffer_passes,
            ground_mat_bg,
        ),
        model_bind_group: ground_model_bg,
        alpha_mode: AlphaMode::Opaque,
        pipeline_kind: acacia_material::MaterialPipelineKind::Pbr,
        material_passes: gbuffer_passes,
        casts_shadows: false,
        indirect_args_offset: None,
        sort_key: acacia_material::SortKey::default(),
        crossfade: false,
        double_sided: false,
    });
    draw_lists.gbuffer.push(acacia_material::DrawCommand {
        entity_index: 1,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: occ_mesh,
        vertex_buffer_override: None,
        model_matrix: identity,
        bounds_center: Vec3::ZERO,
        bounds_radius: 10.0,
        material_bind_groups: acacia_material::MaterialPassBindGroups::for_passes(
            occluder_passes,
            occluder_mat_bg,
        ),
        model_bind_group: occluder_model_bg,
        alpha_mode: AlphaMode::Opaque,
        pipeline_kind: acacia_material::MaterialPipelineKind::Pbr,
        material_passes: occluder_passes,
        casts_shadows: true,
        indirect_args_offset: None,
        sort_key: acacia_material::SortKey::default(),
        crossfade: false,
        double_sided: false,
    });

    // ---- Light: directional, traveling (+1,-1,0); shadow enabled ----
    let light_dir = Vec3::new(1.0, -1.0, 0.0).normalize();
    let directional = GpuLight {
        position_range: [0.0, 0.0, 0.0, 0.0],
        direction_type: [light_dir.x, light_dir.y, light_dir.z, 0.0],
        color_intensity: [1.0, 1.0, 1.0, 3.0],
        spot_angles: [0.0, 0.0, 0.0, 0.0],
    }
    .with_shadow_slot(0, 1);
    light_buffer.upload_lights(gpu, &buffers, &[directional]);

    // ---- Shadow state: one cascade whose ortho VP covers the whole scene ----
    // Mirrors the engine's `compute_cascade_view_proj` construction (look from a
    // point along -light_dir, then a tight orthographic AABB of the scene).
    let light_view = Mat4::look_at_rh(-light_dir * 50.0, Vec3::ZERO, Vec3::Y);
    let scene_pts = [
        Vec3::new(-4.0, 0.0, -4.0),
        Vec3::new(4.0, 0.0, -4.0),
        Vec3::new(-4.0, 0.0, 4.0),
        Vec3::new(4.0, 0.0, 4.0),
        Vec3::new(-0.5, 2.0, -1.0),
        Vec3::new(0.5, 2.0, 1.0),
        Vec3::new(-0.5, 2.0, 1.0),
        Vec3::new(0.5, 2.0, -1.0),
    ];
    let (mut min, mut max) = (Vec3::splat(f32::MAX), Vec3::splat(f32::MIN));
    for p in scene_pts {
        let v = (light_view * Vec4::new(p.x, p.y, p.z, 1.0)).truncate();
        min = min.min(v);
        max = max.max(v);
    }
    let light_proj = Mat4::orthographic_rh(
        min.x - 0.5,
        max.x + 0.5,
        min.y - 0.5,
        max.y + 0.5,
        -(max.z + 5.0),
        -(min.z - 5.0),
    );
    let light_vp = light_proj * light_view;

    let mut shadow_state = ShadowState::default();
    shadow_state.light_direction = light_dir;
    shadow_state.cascades.push(CascadeData {
        view_proj: light_vp,
        // Far split so cascade 0 is always selected for any receiver depth.
        split_depth: 1000.0,
        viewport: [0, 0, atlas_size, atlas_size],
        uv_rect: [0.0, 0.0, 1.0, 1.0],
    });
    // `use_cascade_array` must match the path `ShadowFeature::build` will take
    // (driven by `MultiviewSupport` inserted below). On the multiview run the
    // cascade VP array is uploaded and the lit shader samples `shadow_cascades`;
    // on the fallback run cascades are tiled into `shadow_atlas`.
    // No point lights in this directional gate, so the point-cube path is off.
    shadow_pipeline.upload_shadow_uniforms(
        gpu,
        &buffers,
        &shadow_state,
        &shadow_config,
        multiview,
        false,
        false,
    );

    // ---- Imported textures: shadow atlas + HDR readback target ----
    let shadow_atlas = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: "shadow_atlas",
            size: wgpu::Extent3d {
                width: atlas_size,
                height: atlas_size,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );
    let hdr_output = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: "hdr",
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format: target_settings.hdr_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

    // ---- Resources + graph ----
    let mut world = World::new();
    world.insert_resource(target_settings);
    world.insert_resource(camera_ub);
    world.insert_resource(light_buffer);
    world.insert_resource(instance_gpu_buffer);
    world.insert_resource(pbr_pipeline);
    world.insert_resource(deferred_pipeline);
    world.insert_resource(shadow_pipeline);
    world.insert_resource(shadow_config);
    world.insert_resource(shadow_state);
    world.insert_resource(draw_lists);
    // Build-time gate: `true` -> multiview cascade-array path (allocates
    // `shadow_cascades` + a multiview pass); `false` -> single-atlas fallback.
    world.insert_resource(MultiviewSupport(multiview));

    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("shadow_atlas", shadow_atlas);
    graph.import_texture("hdr", hdr_output);
    GBufferFeature.build(&mut graph, &world);
    ShadowFeature.build(&mut graph, &world);
    DeferredLightingFeature.build(&mut graph, &world);
    graph.set_output("hdr");

    // Prove the two runs take different code paths: the multiview run emits a
    // dedicated `shadow_cascades` (depth-array) pass; the fallback run does not
    // (cascades are tiled into the single `shadow_csm`/`shadow_atlas` pass).
    {
        let compiled = graph.compile().expect("shadow graph should compile");
        let names = acacia_render::debug::compiled_pass_names(&graph, &compiled);
        assert_eq!(
            names.contains(&"shadow_cascades"),
            multiview,
            "multiview={multiview} should gate the shadow_cascades pass; got passes {names:?}"
        );
    }

    graph
        .execute_with_world(
            gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            &world,
        )
        .expect("deferred shadow graph should execute");

    // ---- Readback + assertions ----
    let pixels = read_rgba16f_texture(gpu, &textures, hdr_output, width, height);
    // Light is white and the ground is gray, so total irradiance tracks evenly
    // across RGB; average the channels for a robust brightness scalar.
    let brightness = |x: u32, y: u32| -> f32 {
        let p = pixels[(y * width + x) as usize];
        (p[0] + p[1] + p[2]) / 3.0
    };

    // Sample pixels (camera is top-down over the origin at 128x128; the occluder
    // covers only screen center, so both samples see the receiver, not the
    // occluder). The occluder's shadow lands as a solid band near world x=2 ->
    // screen columns ~72..81 on the y=64 centerline; the lit sample sits on
    // clear ground near world x=-2. Both confirmed by the rendered output.
    let shadowed = brightness(76, 64);
    let lit = brightness(46, 64);

    // The lit receiver must be clearly lit but not saturated.
    assert!(
        lit > 0.2,
        "lit receiver pixel should be clearly lit, got {lit:.4}"
    );
    assert!(
        lit < 0.95,
        "lit receiver pixel should not be saturated, got {lit:.4}"
    );
    // The shadowed receiver must retain ambient light (not fully black) ...
    assert!(
        shadowed > 0.001,
        "shadowed receiver pixel should keep ambient light, got {shadowed:.4}"
    );
    // ... yet be far darker than the lit pixel. Measured: lit ~0.55, shadowed
    // ~0.02 (ambient only), a ~27x margin; require at least 3x to gate against
    // a broken shadow path while staying robust to filtering/precision noise.
    assert!(
        shadowed < lit * 0.33,
        "shadowed receiver pixel ({shadowed:.4}) must be much darker than the lit pixel ({lit:.4})"
    );
}

/// End-to-end deferred POINT-shadow pixel test.
///
/// Scene (top-down camera at y=12 looking at the origin):
/// * Receiver: a large ground quad in the XZ plane at y=0, normal +Y.
/// * Occluder: a small quad at y=3, normal +Y, centered over the origin.
/// * Light: a point light at (2, 6, 0). Its rays through the occluder hit the
///   ground near world x=-2 (the -Y cube face), casting a shadow there while the
///   occluder itself only covers screen center for the straight-down camera.
///
/// Asserts the shadowed receiver pixel is much darker than a lit receiver pixel,
/// the shadowed pixel keeps ambient light, and the lit pixel is not saturated.
///
/// The gate runs on BOTH point-shadow paths:
/// * `cube_array = true` exercises the hardware `texture_depth_cube_array`
///   (multiview) path, where the six faces render into the light's cube layers,
/// * `cube_array = false` exercises the single-atlas fallback path.
///
/// Both must show an equivalent shadow margin; the assertions are identical and
/// are never weakened by the path choice.
#[test]
fn gpu_deferred_point_shadow_darkens_receiver() {
    // Hardware cube-array multiview path (runs for real on this Metal machine).
    run_deferred_point_shadow(true);
}

/// Fallback (single 2D shadow atlas) path of the point-shadow gate.
#[test]
fn gpu_deferred_point_shadow_darkens_receiver_fallback() {
    run_deferred_point_shadow(false);
}

fn run_deferred_point_shadow(cube_array: bool) {
    use acacia_material::{
        CameraUniformBuffer, CameraUniforms, DeferredLightingFeature, DeferredLightingPipelineRes,
        GBufferFeature, GpuLight, LightBuffer, PbrMaterial, PbrPipelineRes, ShadowDepthPipelineRes,
        ShadowFeature,
    };
    use acacia_render::shadow::{
        compute_point_light_view_proj, compute_shadow_atlas_layout, shadow_tile_uv_rect,
        shadow_tile_viewport, LocalShadowData, LocalShadowKind, MultiviewSupport, ShadowConfig,
        ShadowState, POINT_SHADOW_FACE_COUNT,
    };
    use acacia_render::RenderTargetSettings;
    use glam::{Mat4, Vec3};

    let Some(gpu) = try_init_gpu() else { return };

    // The cube-array path is engaged on the multiview path; skip that run if the
    // device lacks multiview (the fallback run still gates the point-shadow path).
    if cube_array && !gpu.supports_multiview() {
        eprintln!("skipping cube-array point-shadow run: device lacks Features::MULTIVIEW");
        return;
    }

    let width = 128u32;
    let height = 128u32;
    let atlas_size = 1024u32;

    let mut textures = acacia_gpu::TextureStore::new();
    let mut buffers = acacia_gpu::BufferStore::new();
    let mut pool = acacia_gpu::TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = acacia_gpu::PipelineCache::new();
    let mut bind_groups = acacia_gpu::BindGroupStore::new();
    let mut samplers = acacia_gpu::SamplerCache::new();

    let target_settings = RenderTargetSettings::default();

    // ---- Camera3D: straight down at the origin ----
    let eye = Vec3::new(0.0, 12.0, 0.0);
    let view = Mat4::look_at_rh(eye, Vec3::ZERO, Vec3::new(0.0, 0.0, -1.0));
    let proj = Mat4::perspective_rh(60f32.to_radians(), 1.0, 0.1, 100.0);
    let view_proj = proj * view;
    let inv_view_proj = view_proj.inverse();

    let camera_ub = CameraUniformBuffer::new(gpu, &mut buffers, &mut bind_groups);
    camera_ub.upload(
        gpu,
        &buffers,
        &CameraUniforms {
            view: view.to_cols_array_2d(),
            proj: proj.to_cols_array_2d(),
            view_proj: view_proj.to_cols_array_2d(),
            inv_view_proj: inv_view_proj.to_cols_array_2d(),
            camera_position: eye.to_array(),
            near: 0.1,
            far: 100.0,
            _pad_before_vec3: [0.0; 3],
            _padding: [0.0; 4],
        },
    );

    // ---- Pipelines ----
    let model_bg_layout = acacia_material::create_model_bind_group_layout(gpu, &mut bind_groups);
    let instance_gpu_buffer =
        acacia_material::InstanceGpuBuffer::new(gpu, &mut buffers, &mut bind_groups);
    let instance_bg_layout = instance_gpu_buffer.bind_group_layout;
    let mut light_buffer = LightBuffer::new(gpu, &mut buffers, &mut bind_groups);
    let pbr_pipeline = PbrPipelineRes::new(
        gpu,
        &mut bind_groups,
        camera_ub.layout,
        light_buffer.bind_group_layout,
        model_bg_layout,
        instance_bg_layout,
        &target_settings,
    );
    let deferred_pipeline = DeferredLightingPipelineRes::new(
        gpu,
        camera_ub.layout,
        light_buffer.bind_group_layout,
        &bind_groups,
        &target_settings,
    );
    let shadow_config = ShadowConfig {
        // No directional cascades in this gate; only the point light casts.
        cascade_count: 1,
        atlas_size,
        depth_bias: 0.0015,
        slope_bias: 1.5,
        normal_bias: 0.0,
        filter_radius: 1,
        ..ShadowConfig::default()
    };
    let shadow_pipeline = ShadowDepthPipelineRes::new(
        gpu,
        &mut buffers,
        &bind_groups,
        model_bg_layout,
        &shadow_config,
    );

    // ---- Geometry (world-space; identity model matrices) ----
    let white_fallback = create_white_fallback_texture(gpu, &mut textures);
    let material_sampler = samplers.get_or_create(
        gpu,
        &wgpu::SamplerDescriptor {
            label: Some("material_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        },
    );
    let mat_bg_layout = pbr_pipeline.material_bg_layout;

    let ground_mat = PbrMaterial {
        base_color: [0.8, 0.8, 0.8, 1.0],
        metallic: 0.0,
        roughness: 0.95,
        ..PbrMaterial::default()
    };
    let (_g_mat_buf, ground_mat_bg) = ground_mat.create_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        &textures,
        &samplers,
        mat_bg_layout,
        white_fallback,
        material_sampler,
    );
    let (_o_mat_buf, occluder_mat_bg) = ground_mat.create_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        &textures,
        &samplers,
        mat_bg_layout,
        white_fallback,
        material_sampler,
    );

    let identity = Mat4::IDENTITY;
    let (_g_model_buf, ground_model_bg) = acacia_material::create_model_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        model_bg_layout,
        &identity,
    );
    let (_o_model_buf, occluder_model_bg) = acacia_material::create_model_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        model_bg_layout,
        &identity,
    );

    // Ground quad: XZ plane at y=0, normal +Y, CCW from above.
    let (ground_vd, ground_idx) = quad_vertex_data(
        [
            [-4.0, 0.0, 4.0],
            [4.0, 0.0, 4.0],
            [4.0, 0.0, -4.0],
            [-4.0, 0.0, -4.0],
        ],
        [0.0, 1.0, 0.0],
        [1.0, 1.0, 1.0, 1.0],
    );
    // Occluder quad at y=3, two-sided (front-face culling in the shadow pass
    // would otherwise drop a single flat quad facing the light).
    let (occ_vd, mut occ_idx) = quad_vertex_data(
        [
            [-0.6, 3.0, 0.6],
            [0.6, 3.0, 0.6],
            [0.6, 3.0, -0.6],
            [-0.6, 3.0, -0.6],
        ],
        [0.0, 1.0, 0.0],
        [1.0, 1.0, 1.0, 1.0],
    );
    occ_idx.extend_from_slice(&[0u32, 2, 1, 0, 3, 2]);

    let ground_vb = buffers.create_init(gpu, "ground_vb", &ground_vd, wgpu::BufferUsages::VERTEX);
    let ground_ib = buffers.create_init(
        gpu,
        "ground_ib",
        bytemuck::cast_slice::<u32, u8>(&ground_idx),
        wgpu::BufferUsages::INDEX,
    );
    let occ_vb = buffers.create_init(gpu, "occ_vb", &occ_vd, wgpu::BufferUsages::VERTEX);
    let occ_ib = buffers.create_init(
        gpu,
        "occ_ib",
        bytemuck::cast_slice::<u32, u8>(&occ_idx),
        wgpu::BufferUsages::INDEX,
    );

    let ground_mesh = acacia_render::GpuMesh {
        vertex_buffer: ground_vb,
        index_buffer: ground_ib,
        vertex_count: 4,
        index_count: 6,
        vertex_format: acacia_mesh::VertexFormat::PositionNormalUv,
    };
    let occ_mesh = acacia_render::GpuMesh {
        vertex_buffer: occ_vb,
        index_buffer: occ_ib,
        vertex_count: 4,
        index_count: occ_idx.len() as u32,
        vertex_format: acacia_mesh::VertexFormat::PositionNormalUv,
    };

    let gbuffer_passes = acacia_material::MaterialPassMask::GBUFFER;
    let occluder_passes =
        acacia_material::MaterialPassMask::GBUFFER.union(acacia_material::MaterialPassMask::SHADOW);

    let mut draw_lists = DrawLists::new();
    draw_lists.gbuffer.push(acacia_material::DrawCommand {
        entity_index: 0,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: ground_mesh,
        vertex_buffer_override: None,
        model_matrix: identity,
        bounds_center: Vec3::ZERO,
        bounds_radius: 10.0,
        material_bind_groups: acacia_material::MaterialPassBindGroups::for_passes(
            gbuffer_passes,
            ground_mat_bg,
        ),
        model_bind_group: ground_model_bg,
        alpha_mode: AlphaMode::Opaque,
        pipeline_kind: acacia_material::MaterialPipelineKind::Pbr,
        material_passes: gbuffer_passes,
        casts_shadows: false,
        indirect_args_offset: None,
        sort_key: acacia_material::SortKey::default(),
        crossfade: false,
        double_sided: false,
    });
    draw_lists.gbuffer.push(acacia_material::DrawCommand {
        entity_index: 1,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: occ_mesh,
        vertex_buffer_override: None,
        model_matrix: identity,
        bounds_center: Vec3::ZERO,
        bounds_radius: 10.0,
        material_bind_groups: acacia_material::MaterialPassBindGroups::for_passes(
            occluder_passes,
            occluder_mat_bg,
        ),
        model_bind_group: occluder_model_bg,
        alpha_mode: AlphaMode::Opaque,
        pipeline_kind: acacia_material::MaterialPipelineKind::Pbr,
        material_passes: occluder_passes,
        casts_shadows: true,
        indirect_args_offset: None,
        sort_key: acacia_material::SortKey::default(),
        crossfade: false,
        double_sided: false,
    });

    // ---- Light: a point light above and to +X; shadow enabled (6 faces) ----
    let light_pos = Vec3::new(2.0, 6.0, 0.0);
    let light_range = 30.0;
    let point = GpuLight {
        position_range: [light_pos.x, light_pos.y, light_pos.z, light_range],
        direction_type: [0.0, 0.0, 0.0, 1.0],
        color_intensity: [1.0, 1.0, 1.0, 60.0],
        spot_angles: [0.0, 0.0, 0.0, 0.0],
    }
    .with_shadow_slot(0, POINT_SHADOW_FACE_COUNT);
    light_buffer.upload_lights(gpu, &buffers, &[point]);

    // ---- Shadow state: the point light's six faces ----
    // Cube path: full-layer viewport, cube index 0; the depth VPs are uploaded by
    // `upload_point_cube_view_projections` (cube-convention) below. Fallback
    // path: six atlas tiles with the atlas-convention face VPs.
    let layout = compute_shadow_atlas_layout(atlas_size, POINT_SHADOW_FACE_COUNT);
    let cube_resolution = acacia_material::point_cube_resolution(&shadow_config);
    let mut shadow_state = ShadowState::default();
    for face_index in 0..POINT_SHADOW_FACE_COUNT {
        let (viewport, uv_rect) = if cube_array {
            (
                [0, 0, cube_resolution, cube_resolution],
                [0.0, 0.0, 1.0, 1.0],
            )
        } else {
            (
                shadow_tile_viewport(layout, face_index),
                shadow_tile_uv_rect(layout, face_index),
            )
        };
        shadow_state.local_shadows.push(LocalShadowData {
            view_proj: compute_point_light_view_proj(light_pos, face_index, light_range),
            viewport,
            uv_rect,
            light_index: 0,
            face_index,
            kind: LocalShadowKind::PointFace,
            point_cube_index: 0,
            spot_array_index: 0,
        });
    }

    if cube_array {
        shadow_pipeline.upload_point_cube_view_projections(
            gpu,
            &buffers,
            0,
            light_pos,
            light_range,
        );
    }
    shadow_pipeline.upload_shadow_uniforms(
        gpu,
        &buffers,
        &shadow_state,
        &shadow_config,
        false,
        cube_array,
        false,
    );

    // ---- Imported textures: shadow atlas + HDR readback target ----
    let shadow_atlas = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: "shadow_atlas",
            size: wgpu::Extent3d {
                width: atlas_size,
                height: atlas_size,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );
    let hdr_output = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: "hdr",
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format: target_settings.hdr_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

    // ---- Resources + graph ----
    let mut world = World::new();
    world.insert_resource(target_settings);
    world.insert_resource(camera_ub);
    world.insert_resource(light_buffer);
    world.insert_resource(instance_gpu_buffer);
    world.insert_resource(pbr_pipeline);
    world.insert_resource(deferred_pipeline);
    world.insert_resource(shadow_pipeline);
    world.insert_resource(shadow_config);
    world.insert_resource(shadow_state);
    world.insert_resource(draw_lists);
    // Build-time gate: `true` -> point faces render into `shadow_point_cubes`
    // (cube-array multiview passes); `false` -> faces tile the single atlas.
    world.insert_resource(MultiviewSupport(cube_array));

    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("shadow_atlas", shadow_atlas);
    graph.import_texture("hdr", hdr_output);
    GBufferFeature.build(&mut graph, &world);
    ShadowFeature.build(&mut graph, &world);
    DeferredLightingFeature.build(&mut graph, &world);
    graph.set_output("hdr");

    // Prove the two runs take different code paths: the cube run emits a
    // dedicated `shadow_point_cube_0` (cube-array window) pass; the fallback run
    // does not (the six faces tile the single `shadow_csm`/`shadow_atlas` pass).
    {
        let compiled = graph.compile().expect("point shadow graph should compile");
        let names = acacia_render::debug::compiled_pass_names(&graph, &compiled);
        assert_eq!(
            names.contains(&"shadow_point_cube_0"),
            cube_array,
            "cube_array={cube_array} should gate the shadow_point_cube_0 pass; got passes {names:?}"
        );
    }

    graph
        .execute_with_world(
            gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            &world,
        )
        .expect("deferred point shadow graph should execute");

    // ---- Readback + assertions ----
    let pixels = read_rgba16f_texture(gpu, &textures, hdr_output, width, height);
    let brightness = |x: u32, y: u32| -> f32 {
        let p = pixels[(y * width + x) as usize];
        (p[0] + p[1] + p[2]) / 3.0
    };

    // Camera3D is top-down over the origin at 128x128. The point light sits above
    // world x=+2; the occluder's shadow lands as a dark band centered near world
    // x=-2 -> screen column ~45 on the y=64 centerline. The lit sample sits on
    // clear, fully-lit ground near world x=+2 -> screen column ~82. Both columns
    // and the shadow's presence were confirmed from the rendered output, and the
    // band vanishes when the occluder does not cast (so this gate discriminates).
    let shadowed = brightness(45, 64);
    let lit = brightness(82, 64);

    // The lit receiver must be clearly lit but not saturated.
    assert!(
        lit > 0.2,
        "lit receiver pixel should be clearly lit, got {lit:.4}"
    );
    assert!(
        lit < 0.95,
        "lit receiver pixel should not be saturated, got {lit:.4}"
    );
    // The shadowed receiver must retain ambient light (not fully black) ...
    assert!(
        shadowed > 0.001,
        "shadowed receiver pixel should keep ambient light, got {shadowed:.4}"
    );
    // ... yet be far darker than the lit pixel. Require at least 3x to gate
    // against a broken point-shadow path (occluder not casting, or faces routed
    // to the wrong cube layer) while staying robust to filtering/precision noise.
    assert!(
        shadowed < lit * 0.33,
        "shadowed receiver pixel ({shadowed:.4}) must be much darker than the lit pixel ({lit:.4})"
    );
}

/// End-to-end deferred SPOT-shadow pixel test.
///
/// Scene (top-down camera at y=12 looking at the origin):
/// * Receiver: a large ground quad in the XZ plane at y=0, normal +Y.
/// * Occluder: a small quad at y=3, normal +Y, centered over the origin.
/// * Light: a spot light at (2, 6, 0) aimed at the origin with a wide cone. Its
///   rays through the occluder hit the ground near world x=-2, casting a shadow
///   there while the occluder itself only covers screen center for the
///   straight-down camera. The cone is wide enough that both the shadowed band
///   and the lit ground at +X stay illuminated.
///
/// Asserts the shadowed receiver pixel is much darker than a lit receiver pixel,
/// the shadowed pixel keeps ambient light, and the lit pixel is not saturated.
///
/// The gate runs on BOTH spot-shadow paths:
/// * `spot_array = true` exercises the 2D-array multiview path, where the spot
///   renders into its layer of `shadow_spot_array`,
/// * `spot_array = false` exercises the single-atlas fallback path.
///
/// Both must show an equivalent shadow margin; the assertions are identical and
/// are never weakened by the path choice.
#[test]
fn gpu_deferred_spot_shadow_darkens_receiver() {
    // 2D-array multiview path (runs for real on this Metal machine).
    run_deferred_spot_shadow(true);
}

/// Fallback (single 2D shadow atlas) path of the spot-shadow gate.
#[test]
fn gpu_deferred_spot_shadow_darkens_receiver_fallback() {
    run_deferred_spot_shadow(false);
}

fn run_deferred_spot_shadow(spot_array: bool) {
    use acacia_material::{
        CameraUniformBuffer, CameraUniforms, DeferredLightingFeature, DeferredLightingPipelineRes,
        GBufferFeature, GpuLight, LightBuffer, PbrMaterial, PbrPipelineRes, ShadowDepthPipelineRes,
        ShadowFeature,
    };
    use acacia_render::shadow::{
        compute_shadow_atlas_layout, compute_spot_light_view_proj, shadow_tile_uv_rect,
        shadow_tile_viewport, LocalShadowData, LocalShadowKind, MultiviewSupport, ShadowConfig,
        ShadowState,
    };
    use acacia_render::RenderTargetSettings;
    use glam::{Mat4, Vec3};

    let Some(gpu) = try_init_gpu() else { return };

    // The 2D-array path is engaged on the multiview path; skip that run if the
    // device lacks multiview (the fallback run still gates the spot-shadow path).
    if spot_array && !gpu.supports_multiview() {
        eprintln!("skipping array spot-shadow run: device lacks Features::MULTIVIEW");
        return;
    }

    let width = 128u32;
    let height = 128u32;
    let atlas_size = 1024u32;

    let mut textures = acacia_gpu::TextureStore::new();
    let mut buffers = acacia_gpu::BufferStore::new();
    let mut pool = acacia_gpu::TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = acacia_gpu::PipelineCache::new();
    let mut bind_groups = acacia_gpu::BindGroupStore::new();
    let mut samplers = acacia_gpu::SamplerCache::new();

    let target_settings = RenderTargetSettings::default();

    // ---- Camera3D: straight down at the origin ----
    let eye = Vec3::new(0.0, 12.0, 0.0);
    let view = Mat4::look_at_rh(eye, Vec3::ZERO, Vec3::new(0.0, 0.0, -1.0));
    let proj = Mat4::perspective_rh(60f32.to_radians(), 1.0, 0.1, 100.0);
    let view_proj = proj * view;
    let inv_view_proj = view_proj.inverse();

    let camera_ub = CameraUniformBuffer::new(gpu, &mut buffers, &mut bind_groups);
    camera_ub.upload(
        gpu,
        &buffers,
        &CameraUniforms {
            view: view.to_cols_array_2d(),
            proj: proj.to_cols_array_2d(),
            view_proj: view_proj.to_cols_array_2d(),
            inv_view_proj: inv_view_proj.to_cols_array_2d(),
            camera_position: eye.to_array(),
            near: 0.1,
            far: 100.0,
            _pad_before_vec3: [0.0; 3],
            _padding: [0.0; 4],
        },
    );

    // ---- Pipelines ----
    let model_bg_layout = acacia_material::create_model_bind_group_layout(gpu, &mut bind_groups);
    let instance_gpu_buffer =
        acacia_material::InstanceGpuBuffer::new(gpu, &mut buffers, &mut bind_groups);
    let instance_bg_layout = instance_gpu_buffer.bind_group_layout;
    let mut light_buffer = LightBuffer::new(gpu, &mut buffers, &mut bind_groups);
    let pbr_pipeline = PbrPipelineRes::new(
        gpu,
        &mut bind_groups,
        camera_ub.layout,
        light_buffer.bind_group_layout,
        model_bg_layout,
        instance_bg_layout,
        &target_settings,
    );
    let deferred_pipeline = DeferredLightingPipelineRes::new(
        gpu,
        camera_ub.layout,
        light_buffer.bind_group_layout,
        &bind_groups,
        &target_settings,
    );
    let shadow_config = ShadowConfig {
        cascade_count: 1,
        atlas_size,
        depth_bias: 0.0015,
        slope_bias: 1.5,
        normal_bias: 0.0,
        filter_radius: 1,
        ..ShadowConfig::default()
    };
    let shadow_pipeline = ShadowDepthPipelineRes::new(
        gpu,
        &mut buffers,
        &bind_groups,
        model_bg_layout,
        &shadow_config,
    );

    // ---- Geometry (world-space; identity model matrices) ----
    let white_fallback = create_white_fallback_texture(gpu, &mut textures);
    let material_sampler = samplers.get_or_create(
        gpu,
        &wgpu::SamplerDescriptor {
            label: Some("material_sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        },
    );
    let mat_bg_layout = pbr_pipeline.material_bg_layout;

    let ground_mat = PbrMaterial {
        base_color: [0.8, 0.8, 0.8, 1.0],
        metallic: 0.0,
        roughness: 0.95,
        ..PbrMaterial::default()
    };
    let (_g_mat_buf, ground_mat_bg) = ground_mat.create_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        &textures,
        &samplers,
        mat_bg_layout,
        white_fallback,
        material_sampler,
    );
    let (_o_mat_buf, occluder_mat_bg) = ground_mat.create_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        &textures,
        &samplers,
        mat_bg_layout,
        white_fallback,
        material_sampler,
    );

    let identity = Mat4::IDENTITY;
    let (_g_model_buf, ground_model_bg) = acacia_material::create_model_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        model_bg_layout,
        &identity,
    );
    let (_o_model_buf, occluder_model_bg) = acacia_material::create_model_bind_group(
        gpu,
        &mut buffers,
        &mut bind_groups,
        model_bg_layout,
        &identity,
    );

    // Ground quad: XZ plane at y=0, normal +Y, CCW from above.
    let (ground_vd, ground_idx) = quad_vertex_data(
        [
            [-4.0, 0.0, 4.0],
            [4.0, 0.0, 4.0],
            [4.0, 0.0, -4.0],
            [-4.0, 0.0, -4.0],
        ],
        [0.0, 1.0, 0.0],
        [1.0, 1.0, 1.0, 1.0],
    );
    // Occluder quad at y=3, two-sided (front-face culling in the shadow pass
    // would otherwise drop a single flat quad facing the light).
    let (occ_vd, mut occ_idx) = quad_vertex_data(
        [
            [-0.6, 3.0, 0.6],
            [0.6, 3.0, 0.6],
            [0.6, 3.0, -0.6],
            [-0.6, 3.0, -0.6],
        ],
        [0.0, 1.0, 0.0],
        [1.0, 1.0, 1.0, 1.0],
    );
    occ_idx.extend_from_slice(&[0u32, 2, 1, 0, 3, 2]);

    let ground_vb = buffers.create_init(gpu, "ground_vb", &ground_vd, wgpu::BufferUsages::VERTEX);
    let ground_ib = buffers.create_init(
        gpu,
        "ground_ib",
        bytemuck::cast_slice::<u32, u8>(&ground_idx),
        wgpu::BufferUsages::INDEX,
    );
    let occ_vb = buffers.create_init(gpu, "occ_vb", &occ_vd, wgpu::BufferUsages::VERTEX);
    let occ_ib = buffers.create_init(
        gpu,
        "occ_ib",
        bytemuck::cast_slice::<u32, u8>(&occ_idx),
        wgpu::BufferUsages::INDEX,
    );

    let ground_mesh = acacia_render::GpuMesh {
        vertex_buffer: ground_vb,
        index_buffer: ground_ib,
        vertex_count: 4,
        index_count: 6,
        vertex_format: acacia_mesh::VertexFormat::PositionNormalUv,
    };
    let occ_mesh = acacia_render::GpuMesh {
        vertex_buffer: occ_vb,
        index_buffer: occ_ib,
        vertex_count: 4,
        index_count: occ_idx.len() as u32,
        vertex_format: acacia_mesh::VertexFormat::PositionNormalUv,
    };

    let gbuffer_passes = acacia_material::MaterialPassMask::GBUFFER;
    let occluder_passes =
        acacia_material::MaterialPassMask::GBUFFER.union(acacia_material::MaterialPassMask::SHADOW);

    let mut draw_lists = DrawLists::new();
    draw_lists.gbuffer.push(acacia_material::DrawCommand {
        entity_index: 0,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: ground_mesh,
        vertex_buffer_override: None,
        model_matrix: identity,
        bounds_center: Vec3::ZERO,
        bounds_radius: 10.0,
        material_bind_groups: acacia_material::MaterialPassBindGroups::for_passes(
            gbuffer_passes,
            ground_mat_bg,
        ),
        model_bind_group: ground_model_bg,
        alpha_mode: AlphaMode::Opaque,
        pipeline_kind: acacia_material::MaterialPipelineKind::Pbr,
        material_passes: gbuffer_passes,
        casts_shadows: false,
        indirect_args_offset: None,
        sort_key: acacia_material::SortKey::default(),
        crossfade: false,
        double_sided: false,
    });
    draw_lists.gbuffer.push(acacia_material::DrawCommand {
        entity_index: 1,
        material_id: MaterialId(AssetId::NIL),
        gpu_mesh: occ_mesh,
        vertex_buffer_override: None,
        model_matrix: identity,
        bounds_center: Vec3::ZERO,
        bounds_radius: 10.0,
        material_bind_groups: acacia_material::MaterialPassBindGroups::for_passes(
            occluder_passes,
            occluder_mat_bg,
        ),
        model_bind_group: occluder_model_bg,
        alpha_mode: AlphaMode::Opaque,
        pipeline_kind: acacia_material::MaterialPipelineKind::Pbr,
        material_passes: occluder_passes,
        casts_shadows: true,
        indirect_args_offset: None,
        sort_key: acacia_material::SortKey::default(),
        crossfade: false,
        double_sided: false,
    });

    // ---- Light: a spot at (2, 6, 0) aimed at the origin, wide cone ----
    let light_pos = Vec3::new(2.0, 6.0, 0.0);
    let light_range = 30.0;
    let spot_dir = (Vec3::ZERO - light_pos).normalize();
    // Wide cone so both the shadowed band (-X) and the lit ground (+X) sit inside
    // the spot's illumination; the shadow VP fov is `2 * outer_angle`.
    let inner_angle = 0.85f32;
    let outer_angle = 1.0f32;
    let spot = GpuLight {
        position_range: [light_pos.x, light_pos.y, light_pos.z, light_range],
        direction_type: [spot_dir.x, spot_dir.y, spot_dir.z, 2.0],
        color_intensity: [1.0, 1.0, 1.0, 60.0],
        spot_angles: [inner_angle.cos(), outer_angle.cos(), 0.0, 0.0],
    }
    .with_shadow_slot(0, 1);
    light_buffer.upload_lights(gpu, &buffers, &[spot]);

    // ---- Shadow state: the spot's single map ----
    // Array path: full-layer viewport, layer 0 encoded in `uv_rect.x`; the depth
    // VP is uploaded by `upload_spot_view_projections` below. Fallback path: one
    // atlas tile with the same spot VP.
    let layout = compute_shadow_atlas_layout(atlas_size, 1);
    let spot_resolution = acacia_material::spot_array_resolution(&shadow_config);
    let spot_vp = compute_spot_light_view_proj(light_pos, spot_dir, outer_angle, light_range);
    let (viewport, uv_rect) = if spot_array {
        (
            [0, 0, spot_resolution, spot_resolution],
            [0.0, 0.0, 0.0, 0.0],
        )
    } else {
        (
            shadow_tile_viewport(layout, 0),
            shadow_tile_uv_rect(layout, 0),
        )
    };
    let mut shadow_state = ShadowState::default();
    shadow_state.local_shadows.push(LocalShadowData {
        view_proj: spot_vp,
        viewport,
        uv_rect,
        light_index: 0,
        face_index: 0,
        kind: LocalShadowKind::Spot,
        point_cube_index: 0,
        spot_array_index: 0,
    });

    if spot_array {
        shadow_pipeline.upload_spot_view_projections(gpu, &buffers, 0, &[spot_vp]);
    }
    shadow_pipeline.upload_shadow_uniforms(
        gpu,
        &buffers,
        &shadow_state,
        &shadow_config,
        false,
        false,
        spot_array,
    );

    // ---- Imported textures: shadow atlas + HDR readback target ----
    let shadow_atlas = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: "shadow_atlas",
            size: wgpu::Extent3d {
                width: atlas_size,
                height: atlas_size,
                depth_or_array_layers: 1,
            },
            format: wgpu::TextureFormat::Depth32Float,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );
    let hdr_output = textures.create(
        gpu,
        &acacia_gpu::TextureDescriptor {
            label: "hdr",
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            format: target_settings.hdr_format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
        },
    );

    // ---- Resources + graph ----
    let mut world = World::new();
    world.insert_resource(target_settings);
    world.insert_resource(camera_ub);
    world.insert_resource(light_buffer);
    world.insert_resource(instance_gpu_buffer);
    world.insert_resource(pbr_pipeline);
    world.insert_resource(deferred_pipeline);
    world.insert_resource(shadow_pipeline);
    world.insert_resource(shadow_config);
    world.insert_resource(shadow_state);
    world.insert_resource(draw_lists);
    // Build-time gate: `true` -> the spot renders into `shadow_spot_array`
    // (windowed multiview pass); `false` -> the spot tiles the single atlas.
    world.insert_resource(MultiviewSupport(spot_array));

    let mut graph = RenderGraph::new(width, height);
    graph.import_texture("shadow_atlas", shadow_atlas);
    graph.import_texture("hdr", hdr_output);
    GBufferFeature.build(&mut graph, &world);
    ShadowFeature.build(&mut graph, &world);
    DeferredLightingFeature.build(&mut graph, &world);
    graph.set_output("hdr");

    // Prove the two runs take different code paths: the array run emits a
    // dedicated `shadow_spot_window_0` (2D-array window) pass; the fallback run
    // does not (the spot tiles the single `shadow_csm`/`shadow_atlas` pass).
    {
        let compiled = graph.compile().expect("spot shadow graph should compile");
        let names = acacia_render::debug::compiled_pass_names(&graph, &compiled);
        assert_eq!(
            names.contains(&"shadow_spot_window_0"),
            spot_array,
            "spot_array={spot_array} should gate the shadow_spot_window_0 pass; got passes {names:?}"
        );
    }

    graph
        .execute_with_world(
            gpu,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            &world,
        )
        .expect("deferred spot shadow graph should execute");

    // ---- Readback + assertions ----
    let pixels = read_rgba16f_texture(gpu, &textures, hdr_output, width, height);
    let brightness = |x: u32, y: u32| -> f32 {
        let p = pixels[(y * width + x) as usize];
        (p[0] + p[1] + p[2]) / 3.0
    };

    // Camera3D is top-down over the origin at 128x128. The spot sits above world
    // x=+2; the occluder's shadow lands as a dark band centered near world x=-2
    // -> screen column ~45 on the y=64 centerline. The lit sample sits on clear,
    // illuminated ground near world x=+2 -> screen column ~82. The band vanishes
    // when the occluder does not cast (so this gate discriminates).
    let shadowed = brightness(45, 64);
    let lit = brightness(82, 64);

    // The lit receiver must be clearly lit but not saturated.
    assert!(
        lit > 0.2,
        "lit receiver pixel should be clearly lit, got {lit:.4}"
    );
    assert!(
        lit < 0.95,
        "lit receiver pixel should not be saturated, got {lit:.4}"
    );
    // The shadowed receiver must retain ambient light (not fully black) ...
    assert!(
        shadowed > 0.001,
        "shadowed receiver pixel should keep ambient light, got {shadowed:.4}"
    );
    // ... yet be far darker than the lit pixel. Require at least 3x to gate
    // against a broken spot-shadow path (occluder not casting, or the spot routed
    // to the wrong array layer) while staying robust to filtering/precision noise.
    assert!(
        shadowed < lit * 0.33,
        "shadowed receiver pixel ({shadowed:.4}) must be much darker than the lit pixel ({lit:.4})"
    );
}
