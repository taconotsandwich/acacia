//! End-to-end GPU pixel test: drive a real `App` + render graph through one
//! frame and assert the tilemap actually rasterises into the framebuffer.
//!
//! Mirrors the structure of `acacia-sprite/tests/full_app_integration.rs`.
//! Skips gracefully on hosts without a wgpu adapter (CI runners without GPU).
//!
//! The scene: a 4×4 tilemap of solid-red tiles, centred at world origin.
//! Atlas is a 4×4 solid-red texture; tile id `0` covers the whole atlas, so
//! every cell renders red regardless of the regular-atlas UV math.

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
use acacia_render::RenderPipeline;
use acacia_sprite::{
    AlphaMode, Camera2D, FilterMode, PixelsPerUnit, ScreenSize, SpritePlugin, SpriteRenderPlugin,
    TextureAtlas,
};
use acacia_tilemap::{
    TileData, Tilemap, TilemapPlugin, TilemapRenderFeature, TilemapRenderPlugin, Tileset,
};
use glam::{UVec2, Vec2};

const TARGET_W: u32 = 32;
const TARGET_H: u32 = 32;
const TARGET_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8UnormSrgb;

fn try_make_owned_gpu() -> Option<GpuDevice> {
    GpuDevice::new(None).ok().or_else(|| {
        eprintln!("skipping tilemap GPU test: no adapter available");
        None
    })
}

fn make_red_atlas_handle(textures: &mut TextureStore, gpu: &GpuDevice) -> Handle<TextureAtlas> {
    // 4x4 RGBA pixels, all opaque red. Premultiplied alpha (alpha=1 ⇒ no
    // change), so the blend produces source red on a black clear.
    let pixels: Vec<u8> = (0..16).flat_map(|_| [255u8, 0, 0, 255]).collect();
    let tex = textures.create(
        gpu,
        &TextureDescriptor {
            label: "tilemap_red_atlas",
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

    let atlas = TextureAtlas {
        key: "tilemap_test_atlas".to_string(),
        texture: None,
        gpu_texture: Some(tex),
        sprites: Vec::new(),
        sprites_by_name: Default::default(),
        width: 4,
        height: 4,
        filter_mode: FilterMode::Linear,
        alpha_mode: AlphaMode::Premultiplied,
    };
    let h = Handle::<TextureAtlas>::new(AssetId::new());
    h.set_loading();
    h.set_loaded(atlas);
    h
}

fn make_loaded_tileset(atlas: Handle<TextureAtlas>) -> Handle<Tileset> {
    let ts = Tileset {
        atlas,
        tile_size: UVec2::new(4, 4),
        tiles: Vec::new(),
    };
    let h = Handle::<Tileset>::new(AssetId::new());
    h.set_loading();
    h.set_loaded(ts);
    h
}

fn make_loaded_tile_data(tiles: Vec<Option<u16>>) -> Handle<TileData> {
    let h = Handle::<TileData>::new(AssetId::new());
    h.set_loading();
    h.set_loaded(TileData { tiles });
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
        label: Some("tilemap_pixel_readback"),
        size: (padded_bpr * TARGET_H) as u64,
        usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("tilemap_pixel_readback_encoder"),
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
    device.poll(wgpu::Maintain::Wait);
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
fn tilemap_pipeline_rasterises_red_tiles_into_framebuffer() {
    let Some(gpu) = try_make_owned_gpu() else {
        return;
    };

    let mut textures = TextureStore::new();
    let output = textures.create(
        &gpu,
        &TextureDescriptor {
            label: "tilemap_pixel_output",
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
    let atlas_handle = make_red_atlas_handle(&mut textures, &gpu);
    let tileset_handle = make_loaded_tileset(atlas_handle);
    let tile_data_handle = make_loaded_tile_data(vec![Some(0); 16]); // 4x4 all tile 0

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
    // ppu=8: a 4-px tile is 0.5 world units. A 4x4 grid is 2 world units
    // wide. Camera half-extents at zoom 1, 32x32 screen: 32/(2*8) = 2.0 →
    // viewport [-2, 2]². Tilemap positioned at (-1, -1) covers [-1, 1]².
    app.add_resource(PixelsPerUnit(8.0));
    app.add_resource(RenderPipeline::new());

    SpritePlugin.build(&mut app);
    SpriteRenderPlugin.build(&mut app);
    TilemapPlugin.build(&mut app);
    TilemapRenderPlugin.build(&mut app);

    // Camera at origin.
    let cam = app.world.spawn();
    app.world.add_component(cam, Camera2D::default());
    app.world.add_component(cam, LocalTransform2D::default());
    app.world.add_component(
        cam,
        GlobalTransform2D {
            position: Vec2::ZERO,
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );

    // Tilemap layer at (-1, -1), 4×4 grid of 0.5-unit tiles → covers [-1, 1]².
    let tilemap_entity = app.world.spawn();
    let tilemap = Tilemap::empty(tileset_handle, tile_data_handle, UVec2::new(4, 4), 0, 0);
    app.world.add_component(tilemap_entity, tilemap);
    app.world.add_component(
        tilemap_entity,
        LocalTransform2D {
            position: Vec2::new(-1.0, -1.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );
    app.world.add_component(
        tilemap_entity,
        GlobalTransform2D {
            position: Vec2::new(-1.0, -1.0),
            rotation: 0.0,
            scale: Vec2::ONE,
        },
    );

    app.run_once();

    // Build + execute the render graph against the output target.
    let mut graph = RenderGraph::new(TARGET_W, TARGET_H);
    graph.import_texture("hdr", output);
    TilemapRenderFeature.build(&mut graph, &app.world);
    graph.set_output("hdr");

    let gpu_ref = app.world.get_resource::<GpuDevice>().unwrap();
    let mut buffers = BufferStore::new();
    let mut pool = TexturePool::new();
    let pipelines = PipelineCache::new();
    let bind_groups = BindGroupStore::new();
    let samplers = SamplerCache::new();

    graph
        .execute_with_world(
            gpu_ref,
            &mut pool,
            &mut textures,
            &mut buffers,
            &pipelines,
            &bind_groups,
            &samplers,
            &app.world,
        )
        .expect("graph execute");

    // Centre pixel (world origin) sits in the middle of the tilemap → red.
    let centre = read_pixel(gpu_ref, &textures, output, TARGET_W / 2, TARGET_H / 2);
    assert!(
        centre[0] > 200 && centre[1] < 64 && centre[2] < 64,
        "centre pixel after tilemap render = {centre:?}; expected red"
    );

    // A pixel near the edge of the framebuffer sits OUTSIDE the tilemap
    // (viewport extends to ±2, tilemap to ±1). Should be the clear colour
    // (default LoadOp::Load over an uninitialised texture; the import
    // semantics deliver transparent black on first use).
    let corner = read_pixel(gpu_ref, &textures, output, 0, 0);
    assert!(
        corner[0] < 32 && corner[1] < 32 && corner[2] < 32,
        "corner pixel = {corner:?}; expected dark (outside tilemap)"
    );
}
