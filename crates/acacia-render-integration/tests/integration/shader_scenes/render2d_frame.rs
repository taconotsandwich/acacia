use acacia_core::{AssetId, Rect, Vector2, Vector2Int};
use acacia_tilemap::engine::tilemap2d::Tilemap2DHandles;
use std::sync::Arc;

use acacia_app::{App, FrameExecution};
use acacia_ecs::transform2d::WorldTransform2D;
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_loader::Handle;
use acacia_render::{
    AcaciaRenderer, FRAME_TARGET_GRAPH_OUTPUT, FrameTarget, FrameTargetKind, RenderTargetSettings, ScreenSize,
    engine::RhiRenderGraph,
};
use acacia_render2d::{
    AcaciaSpritesFeature, Camera2D, PixelsPerUnit, RenderPlugin2D, SpritePlugin, SpriteRenderResources, TextureAtlas,
};
use acacia_rhi::TextureFormat;
use acacia_shader::{ShaderVariantCache, ShaderVariantSet};
use acacia_shader_aot::build_shader_library;
use acacia_shader_groups::CrateRegistry;
use acacia_shader_test_support::{SIZE, loaded, shader_backend, texture};
use acacia_tilemap::{
    TileCell2D, TileData2D, TileDef2D, Tilemap2D, TilemapGpuPreparedFrame, TilemapRenderPlugin2D,
    TilemapRenderResources,
};
use glam::{UVec2, Vec2};

mod sprite_gpu_sort;
mod tilemap_cells;

/// The shader variants a 2D app with tilemaps draws with.
pub(super) const RENDER2D_REGISTRIES: &[(&str, &[ShaderVariantSet])] = &[
    (
        "acacia-render2d",
        acacia_render2d::pipeline::shader_variants::RENDER2D_SHADER_VARIANTS,
    ),
    ("acacia-tilemap", acacia_tilemap::TILEMAP_SHADER_VARIANTS),
];

/// A 64x64 2D app with one white 64x64 tile covering world [-32, 32] on both
/// axes, one world unit to a pixel, and no camera.
pub(super) fn tilemap_app(gpu: &GpuDevice) -> App {
    let mut app = render2d_app(gpu, RENDER2D_REGISTRIES, AcaciaRenderer::new());
    spawn_white_tile(&mut app, gpu);
    app
}

/// A 64x64 2D app drawing through `pipeline` with the shaders of
/// `registries`, one world unit to a pixel, with nothing to draw and no
/// camera.
pub(super) fn render2d_app(gpu: &GpuDevice, registries: &[CrateRegistry], pipeline: AcaciaRenderer) -> App {
    let mut app = render2d_resources(gpu, registries, pipeline);
    add_render2d_plugins(&mut app);
    app
}

/// The app [`render2d_app`] builds, without its plugins.
pub(super) fn render2d_resources(gpu: &GpuDevice, registries: &[CrateRegistry], pipeline: AcaciaRenderer) -> App {
    let mut all_registries = registries.to_vec();
    if !all_registries.iter().any(|(_, sets)| {
        sets.iter()
            .any(|set| set.name == acacia_render::keyed_sort::KEYED_SORT_SHADER)
    }) {
        all_registries.push(("acacia-render", &[acacia_render::shader_registry::KEYED_SORT_VARIANTS]));
    }
    let shaders = Arc::new(build_shader_library(&all_registries, &[shader_backend(gpu)]).unwrap());
    let mut app = App::new();
    app.add_resource(gpu.clone());
    app.add_resource(TextureStore::new());
    app.add_resource(ShaderVariantCache::new(shaders));
    app.add_resource(RenderTargetSettings::default());
    app.add_resource(pipeline);
    app.add_resource(ScreenSize::new(SIZE, SIZE));
    app.add_resource(PixelsPerUnit::new(1.0));
    app
}

/// The plugins [`render2d_app`] draws with.
pub(super) fn add_render2d_plugins(app: &mut App) {
    app.add_plugin(SpritePlugin);
    app.add_plugin(RenderPlugin2D);
    app.add_plugin(TilemapRenderPlugin2D);
}

/// Spawn one white 64x64 tile covering world [-32, 32] on both axes.
pub(super) fn spawn_white_tile(app: &mut App, gpu: &GpuDevice) {
    spawn_tile(app, gpu, [255; 4]);
}

/// Spawn one 64x64 tile of `texel`, an sRGB colour, covering world [-32, 32]
/// on both axes.
pub(super) fn spawn_tile(app: &mut App, gpu: &GpuDevice, texel: [u8; 4]) {
    let atlas = atlas(app, gpu, texel);
    let tileset = loaded(acacia_tilemap::engine::tilemap2d::new_tileset_2d(
        atlas,
        UVec2::splat(SIZE),
        vec![TileDef2D::from_rect(Rect::from_min_max(
            Vector2::ZERO,
            Vector2::splat(SIZE as f32),
        ))],
    ));
    let mut tilemap = Tilemap2D::default()
        .with_tileset_handle(tileset)
        .with_tile_data_handle(Handle::<TileData2D>::new(AssetId::new()));
    // Writing the first tile grows the empty bounds to that one cell.
    tilemap.set_tile(Vector2Int::new(0, 0), TileCell2D::new(0)).unwrap();
    app.world.register_component::<Tilemap2D>("Tilemap2D");
    let entity = app.world.spawn();
    app.world.add_component(entity, tilemap);
    app.world.add_component(
        entity,
        acacia_ecs::Transform2D::identity()
            .with_local_position(Vector2::splat(-32.0))
            .to_world(),
    );
}

/// A loaded white 64x64 atlas.
pub(super) fn white_atlas(app: &mut App, gpu: &GpuDevice) -> Handle<TextureAtlas> {
    atlas(app, gpu, [255; 4])
}

/// A loaded 64x64 atlas of `texel`, an sRGB colour.
pub(super) fn atlas(app: &mut App, gpu: &GpuDevice, texel: [u8; 4]) -> Handle<TextureAtlas> {
    let mut textures = app.world.resource_mut::<TextureStore>();
    let atlas_texture = texture(gpu, &mut textures, TextureFormat::Rgba8UnormSrgb);
    gpu.write_texture(
        acacia_gpu::api::TexelCopyTextureInfo {
            texture: textures.texture(atlas_texture).unwrap(),
            mip_level: 0,
            origin: acacia_rhi::Origin3d::default(),
            aspect: acacia_rhi::TextureAspect::All,
        },
        &texel.repeat((SIZE * SIZE) as usize),
        acacia_rhi::BufferDataLayout {
            offset: 0,
            bytes_per_row: Some(SIZE * 4),
            rows_per_image: Some(SIZE),
        },
        acacia_rhi::Extent3d {
            width: SIZE,
            height: SIZE,
            depth_or_array_layers: 1,
        },
    )
    .unwrap();
    loaded(acacia_render2d::engine::texture_atlas_from_data(
        acacia_render2d::engine::TextureAtlasData {
            gpu_texture: Some(atlas_texture),
            width: SIZE,
            height: SIZE,
            ..Default::default()
        },
    ))
}

fn fixture(gpu: &GpuDevice) -> App {
    let mut app = tilemap_app(gpu);
    let camera = app.world.spawn();
    app.world.add_component(
        camera,
        Camera2D::default()
            .with_viewport(acacia_render::CameraViewport {
                x: 0.25,
                y: 0.125,
                width: 0.5,
                height: 0.5,
            })
            .expect("valid viewport"),
    );
    app.world.add_component(camera, WorldTransform2D::default());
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
        &mut app.world.resource_mut::<TextureStore>(),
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
        let output = texture(&gpu, &mut app.world.resource_mut::<TextureStore>(), format);
        app.world.insert_resource(FrameTarget::imported(
            FrameTargetKind::Swapchain,
            output,
            SIZE,
            SIZE,
            format,
        ));
        app.run_frame(FrameExecution::RenderOnly);
        assert_eq!(app.world.resource::<TilemapGpuPreparedFrame>().draws().len(), 1);

        let mut graph = RhiRenderGraph::new(SIZE, SIZE);
        graph.import_texture(FRAME_TARGET_GRAPH_OUTPUT, output);
        acacia_render::engine::run_feature_passes(&AcaciaSpritesFeature::default(), &mut graph, &app.world);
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
        assert_eq!(app.world.resource::<SpriteRenderResources>().color_format, format);
        assert_eq!(app.world.resource::<TilemapRenderResources>().color_format, format);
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
            assert_eq!(&pixels[start..start + 4], &expected, "{format:?} pixel ({x}, {y})");
        }
        app.world.insert_resource(textures);
    }
}
