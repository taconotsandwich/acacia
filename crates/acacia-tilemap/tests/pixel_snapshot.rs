//! End-to-end GPU pixel test: drive a real `App` + render graph through one
//! frame and assert the tilemap actually rasterises into the framebuffer.
//!
//! Mirrors the structure of `acacia-render2d/tests/full_app_integration.rs`.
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
use acacia_render2d::{
    AlphaMode, Camera2D, FilterMode, PixelsPerUnit, Rect2, ScreenSize, SpritePlugin,
    SpriteRenderPlugin, TextureAtlas,
};
use acacia_tilemap::{
    TileData, TileDef, Tilemap, TilemapPlugin, TilemapRenderFeature, TilemapRenderPlugin, Tileset,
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
    // Single tile id 0 spans the entire 4x4 atlas. The shader now reads UV
    // rects from a per-tile lookup table indexed by tile id, so the tileset
    // must carry at least one `TileDef`.
    let ts = Tileset {
        atlas,
        tile_size: UVec2::new(4, 4),
        tiles: vec![TileDef::from_rect(Rect2::new(
            Vec2::ZERO,
            Vec2::new(4.0, 4.0),
        ))],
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
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
        },
    );
    // Explicitly fill the output texture with a known clear colour (opaque
    // black) so the "outside tilemap" assertion below isn't trusting wgpu's
    // undefined-init behaviour for imported textures. `LoadOp::Load` in the
    // tilemap_forward pass then preserves these bytes outside the
    // tilemap's draw region.
    let clear_pixels: Vec<u8> = (0..TARGET_W * TARGET_H)
        .flat_map(|_| [0u8, 0, 0, 255])
        .collect();
    textures
        .write(
            &gpu,
            output,
            &clear_pixels,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(TARGET_W * 4),
                rows_per_image: Some(TARGET_H),
            },
            wgpu::Extent3d {
                width: TARGET_W,
                height: TARGET_H,
                depth_or_array_layers: 1,
            },
        )
        .expect("clear output texture");

    let atlas_handle = make_red_atlas_handle(&mut textures, &gpu);
    let tileset_handle = make_loaded_tileset(atlas_handle);
    let tile_data_handle = make_loaded_tile_data(vec![Some(0); 16]); // 4x4 all tile 0

    let mut app = App::new();
    app.add_resource(gpu);
    app.add_resource(textures);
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
    let mut textures = app.world.remove_resource::<TextureStore>().unwrap();

    // Build + execute the render graph against the output target.
    let mut graph = RenderGraph::new(TARGET_W, TARGET_H);
    graph.import_texture("hdr", output);
    TilemapRenderFeature::with_target("hdr").build(&mut graph, &app.world);
    graph.set_output("hdr");

    let gpu_ref = app.world.get_resource::<GpuDevice>().unwrap();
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

    // Sample one pixel inside each of the four tilemap quadrants — the
    // tilemap spans world [-1, 1]², so screen pixels in (8..24, 8..24)
    // (the inner half of the 32×32 framebuffer) should all read red. A
    // bug that rendered only some cells, or that flipped the grid origin,
    // or that mis-mapped UVs onto a non-red atlas area, would surface as a
    // black pixel here.
    for &(x, y) in &[
        (12u32, 12u32),               // quadrant min
        (20, 12),                     // quadrant max-x
        (12, 20),                     // quadrant max-y
        (20, 20),                     // quadrant max
        (TARGET_W / 2, TARGET_H / 2), // dead centre
    ] {
        let p = read_pixel(gpu_ref, &textures, output, x, y);
        assert!(
            p[0] > 200 && p[1] < 64 && p[2] < 64,
            "pixel ({x}, {y}) = {p:?}; expected red (inside tilemap)"
        );
    }

    // Sample several pixels OUTSIDE the tilemap (viewport extends to ±2,
    // tilemap to ±1, so the outer ring of the 32×32 framebuffer is
    // outside). These must stay at the explicit clear colour written
    // before the graph ran.
    for &(x, y) in &[
        (0u32, 0u32),                 // top-left corner
        (TARGET_W - 1, 0),            // top-right
        (0, TARGET_H - 1),            // bottom-left
        (TARGET_W - 1, TARGET_H - 1), // bottom-right
        (TARGET_W / 2, 1),            // top centre
    ] {
        let p = read_pixel(gpu_ref, &textures, output, x, y);
        assert!(
            p[0] < 32 && p[1] < 32 && p[2] < 32,
            "pixel ({x}, {y}) = {p:?}; expected the dark clear colour"
        );
    }
}
