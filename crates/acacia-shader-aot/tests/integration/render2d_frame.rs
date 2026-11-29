use std::sync::Arc;

use acacia_app::{App, FrameExecution};
use acacia_core::{Asset, AssetId};
use acacia_ecs::transform2d::GlobalTransform2D;
use acacia_gpu::{GpuDevice, TextureDescriptor, TextureFormat, TextureHandle, TextureStore};
use acacia_loader::Handle;
use acacia_render::{
    FRAME_TARGET_GRAPH_OUTPUT, FrameTarget, FrameTargetKind, RenderGraph, RenderPipeline,
    RenderTargetSettings, ScreenSize, feature::RenderFeature,
};
use acacia_render2d::{
    Camera2D, PixelsPerUnit, Rect2, RenderPlugin2D, SpritePlugin, SpriteRenderResources,
    SpritesFeature, TextureAtlas,
};
use acacia_shader::{ShaderVariantCache, ShaderVariantSet};
use acacia_shader_aot::{ShaderBackend, build_shader_library};
use acacia_shader_groups::CrateRegistry;
use acacia_tilemap::{
    RectInt, TileCell, TileData, TileDef, Tilemap2D, TilemapGpuPreparedFrame, TilemapRenderPlugin,
    TilemapRenderResources, Tileset,
};
use glam::{IVec2, UVec2, Vec2};

pub(super) const SIZE: u32 = 64;

pub(super) fn loaded<T: Asset>(value: T) -> Handle<T> {
    let handle = Handle::new(AssetId::new());
    handle.set_loading();
    handle.set_loaded(value);
    handle
}

pub(super) fn texture(
    gpu: &GpuDevice,
    textures: &mut TextureStore,
    format: TextureFormat,
) -> TextureHandle {
    textures.create(
        gpu,
        &TextureDescriptor {
            label: "render2d_frame_fixture",
            size: acacia_gpu::Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
            format,
            usage: acacia_gpu::TextureUsages::RENDER_ATTACHMENT
                | acacia_gpu::TextureUsages::TEXTURE_BINDING
                | acacia_gpu::TextureUsages::COPY_SRC
                | acacia_gpu::TextureUsages::COPY_DST,
            mip_level_count: 1,
            sample_count: 1,
            dimension: acacia_gpu::TextureDimension::D2,
        },
    )
}

pub(super) fn shader_backend(gpu: &GpuDevice) -> ShaderBackend {
    match gpu.backend().id {
        acacia_gpu::BackendId::METAL => ShaderBackend::Metal,
        acacia_gpu::BackendId::WGPU => ShaderBackend::Wgpu,
        acacia_gpu::BackendId::VULKAN => ShaderBackend::Ash,
        backend => panic!("unsupported 2D fixture backend: {backend:?}"),
    }
}

/// The shader variants a 2D app with tilemaps draws with.
pub(super) const RENDER2D_REGISTRIES: &[(&str, &[ShaderVariantSet])] = &[
    (
        "acacia-render2d",
        acacia_render2d::pipeline::RENDER2D_SHADER_VARIANTS,
    ),
    ("acacia-tilemap", acacia_tilemap::TILEMAP_SHADER_VARIANTS),
];

/// A 64x64 2D app with one white 64x64 tile covering world [-32, 32] on both
/// axes, one world unit to a pixel, and no camera.
pub(super) fn tilemap_app(gpu: &GpuDevice) -> App {
    let mut app = render2d_app(gpu, RENDER2D_REGISTRIES, RenderPipeline::new());
    spawn_white_tile(&mut app, gpu);
    app
}

/// A 64x64 2D app drawing through `pipeline` with the shaders of
/// `registries`, one world unit to a pixel, with nothing to draw and no
/// camera.
pub(super) fn render2d_app(
    gpu: &GpuDevice,
    registries: &[CrateRegistry],
    pipeline: RenderPipeline,
) -> App {
    let mut app = render2d_resources(gpu, registries, pipeline);
    add_render2d_plugins(&mut app);
    app
}

/// The app [`render2d_app`] builds, without its plugins.
pub(super) fn render2d_resources(
    gpu: &GpuDevice,
    registries: &[CrateRegistry],
    pipeline: RenderPipeline,
) -> App {
    let shaders = Arc::new(build_shader_library(registries, &[shader_backend(gpu)]).unwrap());
    let mut app = App::new();
    app.add_resource(gpu.clone());
    app.add_resource(TextureStore::new());
    app.add_resource(ShaderVariantCache::new(shaders));
    app.add_resource(RenderTargetSettings::default());
    app.add_resource(pipeline);
    app.add_resource(ScreenSize {
        width: SIZE,
        height: SIZE,
    });
    app.add_resource(PixelsPerUnit(1.0));
    app
}

/// The plugins [`render2d_app`] draws with.
pub(super) fn add_render2d_plugins(app: &mut App) {
    app.add_plugin(SpritePlugin);
    app.add_plugin(RenderPlugin2D);
    app.add_plugin(TilemapRenderPlugin);
}

/// Spawn one white 64x64 tile covering world [-32, 32] on both axes.
pub(super) fn spawn_white_tile(app: &mut App, gpu: &GpuDevice) {
    spawn_tile(app, gpu, [255; 4]);
}

/// Spawn one 64x64 tile of `texel`, an sRGB colour, covering world [-32, 32]
/// on both axes.
pub(super) fn spawn_tile(app: &mut App, gpu: &GpuDevice, texel: [u8; 4]) {
    let atlas = atlas(app, gpu, texel);
    let tileset = loaded(Tileset {
        atlas,
        tile_size: UVec2::splat(SIZE),
        tiles: vec![TileDef::from_rect(Rect2::new(
            Vec2::ZERO,
            Vec2::splat(SIZE as f32),
        ))],
    });
    let mut tilemap = Tilemap2D::empty(
        tileset,
        Handle::<TileData>::new(AssetId::new()),
        RectInt::default(),
        0,
        0,
    );
    // Writing the first tile grows the empty bounds to that one cell.
    tilemap
        .set_tile(IVec2::new(0, 0), TileCell::new(0))
        .unwrap();
    app.world.register_component::<Tilemap2D>("Tilemap2D");
    let entity = app.world.spawn();
    app.world.add_component(entity, tilemap);
    app.world.add_component(
        entity,
        GlobalTransform2D {
            position: Vec2::splat(-32.0),
            ..Default::default()
        },
    );
}

/// A loaded white 64x64 atlas.
pub(super) fn white_atlas(app: &mut App, gpu: &GpuDevice) -> Handle<TextureAtlas> {
    atlas(app, gpu, [255; 4])
}

/// A loaded 64x64 atlas of `texel`, an sRGB colour.
pub(super) fn atlas(app: &mut App, gpu: &GpuDevice, texel: [u8; 4]) -> Handle<TextureAtlas> {
    let textures = app.world.resource_mut::<TextureStore>();
    let atlas_texture = texture(gpu, textures, TextureFormat::Rgba8UnormSrgb);
    gpu.write_texture(
        acacia_gpu::api::TexelCopyTextureInfo {
            texture: textures.texture(atlas_texture).unwrap(),
            mip_level: 0,
            origin: acacia_gpu::api::Origin3d::default(),
            aspect: acacia_gpu::api::TextureAspect::All,
        },
        &texel.repeat((SIZE * SIZE) as usize),
        acacia_gpu::api::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(SIZE * 4),
            rows_per_image: Some(SIZE),
        },
        acacia_gpu::api::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
    )
    .unwrap();
    loaded(TextureAtlas {
        gpu_texture: Some(atlas_texture),
        width: SIZE,
        height: SIZE,
        ..Default::default()
    })
}

fn fixture(gpu: &GpuDevice) -> App {
    let mut app = tilemap_app(gpu);
    let camera = app.world.spawn();
    app.world.add_component(
        camera,
        Camera2D {
            viewport: [0.25, 0.125, 0.5, 0.5],
            ..Default::default()
        },
    );
    app.world
        .add_component(camera, GlobalTransform2D::default());
    app
}

#[test]
fn tilemap_draw_matches_drawable_acquired_after_update_and_changed_between_frames() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut app = fixture(&gpu);
    let initial = texture(
        &gpu,
        app.world.resource_mut::<TextureStore>(),
        TextureFormat::Rgba8UnormSrgb,
    );
    app.world.insert_resource(FrameTarget::imported(
        FrameTargetKind::Swapchain,
        initial,
        SIZE,
        SIZE,
        TextureFormat::Rgba8UnormSrgb,
    ));
    app.run_frame(FrameExecution::RenderOnly);
    for format in [TextureFormat::Rgba8UnormSrgb, TextureFormat::Bgra8UnormSrgb] {
        // Match the native window: simulation runs with no current drawable.
        app.world.remove_resource::<FrameTarget>();
        app.run_frame(FrameExecution::UpdateOnly);
        let output = texture(&gpu, app.world.resource_mut::<TextureStore>(), format);
        app.world.insert_resource(FrameTarget::imported(
            FrameTargetKind::Swapchain,
            output,
            SIZE,
            SIZE,
            format,
        ));
        app.run_frame(FrameExecution::RenderOnly);
        assert_eq!(
            app.world
                .resource::<TilemapGpuPreparedFrame>()
                .draws()
                .len(),
            1
        );

        let mut graph = RenderGraph::new(SIZE, SIZE);
        graph.import_texture(FRAME_TARGET_GRAPH_OUTPUT, output);
        SpritesFeature::default().build(&mut graph, &app.world);
        graph.set_output(FRAME_TARGET_GRAPH_OUTPUT);
        let mut textures = app.world.remove_resource::<TextureStore>().unwrap();
        graph
            .execute_with_world(
                &gpu,
                &mut acacia_gpu::TexturePool::new(),
                &mut acacia_gpu::BufferPool::new(),
                &mut textures,
                &mut acacia_gpu::BufferStore::new(),
                &acacia_gpu::PipelineCache::new(),
                &acacia_gpu::BindGroupStore::new(),
                &acacia_gpu::SamplerCache::new(),
                &app.world,
            )
            .expect("submit the production tilemap painter pass");
        assert_eq!(
            app.world.resource::<SpriteRenderResources>().color_format,
            format
        );
        assert_eq!(
            app.world.resource::<TilemapRenderResources>().color_format,
            format
        );
        let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
            &gpu,
            textures.texture(output).unwrap(),
            SIZE,
            SIZE,
        ));
        for (x, y, expected) in [
            (20, 20, [255; 4]),
            (16, 8, [255; 4]),
            (47, 39, [255; 4]),
            (15, 20, [0, 0, 0, 255]),
            (48, 20, [0, 0, 0, 255]),
            (20, 7, [0, 0, 0, 255]),
            (20, 40, [0, 0, 0, 255]),
        ] {
            let start = ((y * SIZE + x) * 4) as usize;
            assert_eq!(
                &pixels[start..start + 4],
                &expected,
                "{format:?} pixel ({x}, {y})"
            );
        }
        app.world.insert_resource(textures);
    }
}
