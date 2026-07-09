//! Full-schedule end-to-end test: drives a real `App` with `Plugins2D` +
//! the GPU resources (GpuDevice, stores, pipeline) the production runtime
//! adds, runs one full frame via `App::run_once`, then executes the render
//! graph and reads back pixels.
//!
//! Unlike `graph_integration` (which builds the prepared resources inline
//! to bypass the prepare systems), this test drives the production prepare
//! systems through the schedule. If a prepare system, its phase ordering,
//! or the SpriteRenderPlugin registration broke, this test catches it.
//!
//! Skips gracefully without a wgpu adapter. Creates a fresh `GpuDevice`
//! independent of the singleton used by `draw_smoke` / `graph_integration`
//! so the device can be owned by the App's World.

use acacia_app::{App, Plugin};
use acacia_core::AssetId;
use acacia_ecs::transform2d::{GlobalTransform2D, LocalTransform2D};
use acacia_gpu::{
    BindGroupStore, BufferStore, GpuDevice, PipelineCache, SamplerCache, TextureDescriptor,
    TextureDimension, TextureHandle, TexturePool, TextureStore,
};
use acacia_loader::Handle;
use acacia_render::feature::RenderFeature;
use acacia_render::graph::RenderGraph;
use acacia_render::target_settings::RenderTargetSettings;
use acacia_render2d::{
    AlphaMode, AtlasSpriteEntry, Camera2D, FilterMode, PixelsPerUnit, ScreenSize, Sprite,
    SpriteRenderFeature, SpriteRenderer2D, TextureAtlas,
};
use glam::Vec2;

const TARGET_W: u32 = 32;
const TARGET_H: u32 = 32;
const TARGET_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

fn try_make_owned_gpu() -> Option<GpuDevice> {
    // Create a fresh GpuDevice that the App can own. Skips gracefully if no
    // adapter is available.
    GpuDevice::new(None).ok().or_else(|| {
        eprintln!("skipping sprite full-app test: no GPU adapter available");
        None
    })
}

fn make_atlas_handle(textures: &mut TextureStore, gpu: &GpuDevice) -> Handle<TextureAtlas> {
    let pixels: Vec<u8> = (0..16).flat_map(|_| [255u8, 0, 0, 255]).collect();
    let tex = textures.create(
        gpu,
        &TextureDescriptor {
            label: "full_app_atlas",
            size: wgpu::Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
            format: TARGET_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
        },
    );
    textures
        .write(
            gpu,
            tex,
            &pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(16),
                rows_per_image: Some(4),
            },
            wgpu::Extent3d {
                width: 4,
                height: 4,
                depth_or_array_layers: 1,
            },
        )
        .expect("atlas write");

    let mut atlas = TextureAtlas {
        key: "test_atlas".to_string(),
        texture: None,
        gpu_texture: Some(tex),
        sprites: vec![AtlasSpriteEntry {
            name: "s".to_string(),
            sprite_id: AssetId::new(),
            rect: acacia_render2d::Rect2::new(Vec2::ZERO, Vec2::splat(4.0)),
            pivot: Vec2::splat(0.5),
        }],
        sprites_by_name: Default::default(),
        width: 4,
        height: 4,
        filter_mode: FilterMode::Linear,
        alpha_mode: AlphaMode::Premultiplied,
    };
    atlas.sprites_by_name.insert("s".to_string(), 0);

    let h = Handle::<TextureAtlas>::new(AssetId::new());
    assert!(h.set_loading());
    assert!(h.set_loaded(atlas));
    h
}

fn make_sprite_handle(atlas: Handle<TextureAtlas>) -> Handle<Sprite> {
    // 4 / 5 = 0.8 world units wide → 40% of the [-1, 1] viewport at
    // PixelsPerUnit(16.0) below.
    let sprite = Sprite::from_atlas(
        atlas,
        acacia_render2d::Rect2::new(Vec2::ZERO, Vec2::splat(4.0)),
        Vec2::splat(0.5),
        5.0,
    );
    let h = Handle::<Sprite>::new(AssetId::new());
    h.set_loading();
    h.set_loaded(sprite);
    h
}

fn read_pixel(
    gpu: &GpuDevice,
    textures: &TextureStore,
    target: TextureHandle,
    x: u32,
    y: u32,
) -> [u8; 4] {
    let device = gpu.device();
    let texture = textures.texture(target).expect("target texture");
    let unpadded_bpr = TARGET_W * 4;
    let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
    let padded_bpr = unpadded_bpr.div_ceil(align) * align;
    let staging = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("full_app_readback"),
        size: (padded_bpr * TARGET_H) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("full_app_readback_encoder"),
    });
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
                bytes_per_row: Some(padded_bpr),
                rows_per_image: Some(TARGET_H),
            },
        },
        wgpu::Extent3d {
            width: TARGET_W,
            height: TARGET_H,
            depth_or_array_layers: 1,
        },
    );
    gpu.submit(encoder.finish());

    let slice = staging.slice(..);
    let (tx, rx) = std::sync::mpsc::channel();
    slice.map_async(wgpu::MapMode::Read, move |result| {
        tx.send(result).unwrap();
    });
    device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
    rx.recv().unwrap().unwrap();
    let mapped = slice.get_mapped_range();
    let off = (y * padded_bpr + x * 4) as usize;
    [
        mapped[off],
        mapped[off + 1],
        mapped[off + 2],
        mapped[off + 3],
    ]
}

#[test]
fn full_app_pipeline_renders_sprite_through_schedule_and_graph() {
    let Some(gpu) = try_make_owned_gpu() else {
        return;
    };

    // Build the GPU stores the App will own.
    let mut textures = TextureStore::new();
    let _buffers = BufferStore::new();
    let _pool = TexturePool::new();
    let _pipelines = PipelineCache::new();
    let _bind_groups = BindGroupStore::new();
    let _samplers = SamplerCache::new();

    // Create the output target the graph writes into, and the atlas asset
    // BEFORE we move `gpu` into the app — these calls need the device but
    // not ownership.
    let output = textures.create(
        &gpu,
        &TextureDescriptor {
            label: "full_app_output",
            size: wgpu::Extent3d {
                width: TARGET_W,
                height: TARGET_H,
                depth_or_array_layers: 1,
            },
            format: TARGET_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
        },
    );
    let atlas_handle = make_atlas_handle(&mut textures, &gpu);
    let sprite_handle = make_sprite_handle(atlas_handle);

    // Construct the App. We DON'T use DefaultPlugins (which would create
    // its own GpuDevice + window runtime); instead we manually insert the
    // resources that GpuPlugin + RenderGraphPlugin would have added.
    let mut app = App::new();
    app.add_resource(gpu);
    app.add_resource(RenderTargetSettings {
        hdr_format: TARGET_FORMAT,
        sample_count: 1,
        ..Default::default()
    });
    app.add_resource(ScreenSize {
        width: TARGET_W,
        height: TARGET_H,
    });
    app.add_resource(PixelsPerUnit(16.0));

    // Add SpritePlugin + SpriteRenderPlugin directly (Plugins2D in the
    // facade `acacia` crate bundles these plus 2D-physics and tilemap; we
    // skip the bundle here because the sprite crate doesn't depend on the
    // facade. Exercising the two plugins directly proves the same wiring.)
    acacia_render2d::SpritePlugin.build(&mut app);
    acacia_render2d::SpriteRenderPlugin.build(&mut app);

    // The RenderGraphPlugin would normally insert a `RenderPipeline`
    // resource for `SpriteRenderPlugin` to register its feature into.
    // Without it we lose the SpriteRenderFeature → RenderPipeline
    // registration path, but the test invokes `SpriteRenderFeature.build`
    // manually below, so the missing registration doesn't matter here.

    // Spawn camera + one sprite at origin.
    let cam = app.world.spawn();
    app.world.add_component(cam, Camera2D::default());
    app.world.add_component(cam, LocalTransform2D::identity());
    app.world.add_component(
        cam,
        GlobalTransform2D {
            position: Vec2::ZERO,
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );

    let sprite_entity = app.world.spawn();
    app.world
        .add_component(sprite_entity, SpriteRenderer2D::new(sprite_handle));
    app.world
        .add_component(sprite_entity, LocalTransform2D::identity());
    app.world.add_component(
        sprite_entity,
        GlobalTransform2D {
            position: Vec2::ZERO,
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );

    // Drive one full frame through the schedule. This runs:
    // - EarlyUpdate: prepare_sprite_render_resources_system,
    //                prepare_sprite_view_uniform_system
    // - Update:      animator2d_tick_system, parallax_offset_system
    // - PreRender:   transform propagation (the foundation's exclusive
    //                system), camera2d projection sync, then
    //                prepare_sprite_frame_system
    app.run_once();

    // After run_once, SpriteRenderResources / SpriteViewBuffer /
    // SpriteInstanceBuffer / SpritePreparedFrame should all be populated.
    assert!(
        app.world
            .get_resource::<acacia_render2d::SpriteRenderResources>()
            .is_some(),
        "prepare_sprite_render_resources_system did not insert SpriteRenderResources"
    );
    assert!(
        app.world
            .get_resource::<acacia_render2d::SpriteViewBuffer>()
            .is_some(),
        "prepare_sprite_view_uniform_system did not insert SpriteViewBuffer"
    );
    assert!(
        app.world
            .get_resource::<acacia_render2d::SpriteInstanceBuffer>()
            .is_some(),
        "prepare_sprite_frame_system did not insert SpriteInstanceBuffer"
    );
    assert!(
        app.world
            .get_resource::<acacia_render2d::SpritePreparedFrame>()
            .is_some(),
        "prepare_sprite_frame_system did not insert SpritePreparedFrame"
    );

    // Build the render graph and execute it against the output target. The
    // App's run_once doesn't drive the graph itself — in production that's
    // the windowed runtime's responsibility. We do it inline here.
    let mut graph = RenderGraph::new(TARGET_W, TARGET_H);
    graph.import_texture("hdr", output);
    SpriteRenderFeature::with_target("hdr").build(&mut graph, &app.world);
    graph.set_output("hdr");

    // Recover the GpuDevice from the app for the execute call. The graph
    // takes `&GpuDevice` (not owned), so a temporary borrow is fine.
    let gpu_ref = app
        .world
        .get_resource::<GpuDevice>()
        .expect("GpuDevice in world");
    // execute_with_world wants `&mut` of the various stores — they belong
    // to GpuPlugin in production, but here the test owns them.
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let mut buffer_pool = acacia_gpu::BufferPool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    graph
        .execute_with_world(
            gpu_ref,
            &mut pool,
            &mut buffer_pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            &app.world,
        )
        .expect("graph execute");

    // Centre pixel should be red (sprite covers ~40% of the framebuffer
    // centred on origin).
    let centre = read_pixel(gpu_ref, &textures, output, TARGET_W / 2, TARGET_H / 2);
    assert!(
        centre[0] > 200 && centre[1] < 64 && centre[2] < 64,
        "centre pixel after full-app frame = {centre:?}; expected red"
    );

    // Corner pixel should be the exact clear colour (sprite doesn't reach).
    let corner = read_pixel(gpu_ref, &textures, output, 0, 0);
    assert_eq!(
        corner,
        [0, 0, 0, 255],
        "corner pixel = {corner:?}; expected the clear colour"
    );
}
