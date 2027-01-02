use acacia_core::engine::ToScript;
use acacia_core::{AssetId, Rect, Vector2};
use acacia_terrain2d::engine::Terrain2DProfileHandle;
use std::sync::Arc;

use acacia_app::{App, FrameExecution};
use acacia_ecs::WorldTransform2D;
use acacia_gpu::api::{CommandEncoderDescriptor, TexelCopyBufferInfo, TexelCopyTextureInfo};
use acacia_gpu::{GpuDevice, GpuTextureId, TextureStore};
use acacia_image::{ImageFormat, ImageLoader, Texture};
use acacia_light2d::{AcaciaLightRenderFeature2D, LightActive2D, LightPlugin2D};
use acacia_loader::AssetServer;
use acacia_render::{
    AcaciaRenderer, FRAME_TARGET_GRAPH_OUTPUT, FrameTarget, FrameTargetKind, RenderTargetSettings, ScreenSize,
    engine::RhiRenderGraph,
};
use acacia_render2d::{
    AcaciaSpritesFeature, Camera2D, PixelsPerUnit, RenderPlugin2D, SPRITE_NORMAL_TARGET, SpritePlugin,
};
use acacia_rhi::{
    BufferDataLayout, BufferDescriptor, BufferUsages, COPY_BYTES_PER_ROW_ALIGNMENT, Extent3d, Origin3d, TextureAspect,
    TextureFormat,
};
use acacia_shader::ShaderVariantCache;
use acacia_shader_aot::build_shader_library;
use acacia_terrain2d::{
    SHAPE_SHADER_VARIANTS, ShapeAngleRange, ShapeFill, ShapePointStyle, Terrain2D, TerrainPlugin2D,
    TerrainRenderPlugin2D,
};
use glam::Vec2;

use acacia_shader_test_support::{SIZE, loaded, shader_backend, texture};

fn image(server: &AssetServer, rgba: [u8; 4]) -> AssetId {
    let id = AssetId::new();
    let mut bytes = b"ATEX".to_vec();
    for word in [acacia_image::ATEX_VERSION, 1, 1, ImageFormat::Rgba8.stable_id(), 1, 4] {
        bytes.extend_from_slice(&word.to_le_bytes());
    }
    bytes.extend_from_slice(&rgba);
    assert!(server.load_from_bytes::<Texture>(id, &bytes).get().is_some());
    id
}

fn fixture(gpu: &GpuDevice, lit: bool, normal_rgba: [u8; 4], reflected: bool) -> (App, GpuTextureId, GpuTextureId) {
    let registries = [
        ("acacia-render", acacia_render::shader_registry::SHARED_VARIANT_SETS),
        ("acacia-render2d", acacia_render2d::RENDER2D_SHADER_VARIANTS),
        ("acacia-terrain2d", SHAPE_SHADER_VARIANTS),
        ("acacia-light2d", acacia_light2d::shader_registry::VARIANT_SETS),
    ];
    let shaders = build_shader_library(&registries, &[shader_backend(gpu)]).unwrap();
    let mut app = App::new();
    app.add_resource(gpu.clone());
    app.add_resource(TextureStore::new());
    app.add_resource(ShaderVariantCache::new(Arc::new(shaders)));
    app.add_resource(RenderTargetSettings::default());
    app.add_resource(AcaciaRenderer::new());
    app.add_resource(ScreenSize::new(SIZE, SIZE));
    app.add_resource(PixelsPerUnit::new(1.0));
    app.add_plugin(SpritePlugin);
    app.add_plugin(RenderPlugin2D);
    app.add_plugin(TerrainPlugin2D);
    app.add_plugin(TerrainRenderPlugin2D);
    if lit {
        app.add_plugin(LightPlugin2D);
    }
    let mut server = app.world.resource_mut::<AssetServer>();
    server.register_loader(ImageLoader);
    let fill = image(&server, [0, 0, 255, 255]);
    let normal = image(&server, normal_rgba);

    let mut textures = app.world.remove_resource::<TextureStore>().unwrap();
    let atlas_texture = texture(gpu, &mut textures, TextureFormat::Rgba8UnormSrgb);
    textures
        .write(
            gpu,
            atlas_texture,
            &[255, 0, 0, 255].repeat((SIZE * SIZE) as usize),
            BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(SIZE * 4),
                rows_per_image: Some(SIZE),
            },
            Extent3d {
                width: SIZE,
                height: SIZE,
                depth_or_array_layers: 1,
            },
        )
        .unwrap();
    let atlas = loaded(acacia_render2d::engine::texture_atlas_from_data(
        acacia_render2d::engine::TextureAtlasData {
            gpu_texture: Some(atlas_texture),
            width: SIZE,
            height: SIZE,
            ..Default::default()
        },
    ));
    let mut edge = acacia_render2d::engine::sprite_from_atlas(
        atlas,
        Rect::from_min_max(Vector2::ZERO, Vector2::splat(8.0)),
        Vec2::splat(0.5),
        1.0,
    );
    let normal_image = app
        .world
        .resource::<AssetServer>()
        .get_handle::<Texture>(normal)
        .unwrap()
        .get()
        .unwrap();
    acacia_render2d::engine::set_sprite_normal_map(&mut edge, Some(loaded(normal_image.as_ref().clone())));
    let mut terrain = Terrain2D::default();
    terrain.set_fill_pixels_per_unit(1.0).unwrap();
    terrain.set_profile_handle(loaded(acacia_terrain2d::engine::new_shape_profile(
        ShapeFill {
            texture: Some(fill),
            normal_map: Some(normal),
            offset: 0.0,
        },
        vec![ShapeAngleRange {
            start: -45.0,
            end: 45.0,
            order: 0,
            sprites: vec![loaded(edge)],
        }],
        Vec::new(),
    )));
    let square = [
        Vec2::new(-16.0, -16.0),
        Vec2::new(16.0, -16.0),
        Vec2::new(16.0, 16.0),
        Vec2::new(-16.0, 16.0),
    ]
    .map(|position| acacia_spline::SplinePoint2D {
        position: position.to_script(),
        ..acacia_spline::SplinePoint2D::default()
    });
    terrain
        .set_spline(
            acacia_spline::Spline2D::default()
                .with_points(square.to_vec())
                .unwrap()
                .with_closed(true),
            acacia_spline::SplineData::new(vec![ShapePointStyle::default(); square.len()]),
        )
        .unwrap();
    let entity = app.world.spawn();
    app.world.add_component(entity, terrain);
    app.world.add_component(
        entity,
        acacia_ecs::Transform2D::identity()
            .with_local_scale(if reflected {
                Vector2::new(-1.0, 1.0)
            } else {
                Vector2::ONE
            })
            .to_world(),
    );
    let camera = app.world.spawn();
    app.world.add_component(camera, Camera2D::default());
    app.world.add_component(camera, WorldTransform2D::default());
    let color = texture(gpu, &mut textures, TextureFormat::Rgba8UnormSrgb);
    let normal = texture(gpu, &mut textures, TextureFormat::Rgba16Float);
    app.world.insert_resource(textures);
    app.add_resource(FrameTarget::imported(
        FrameTargetKind::Swapchain,
        color,
        SIZE,
        SIZE,
        TextureFormat::Rgba8UnormSrgb,
    ));
    (app, color, normal)
}

fn draw(app: &mut App, gpu: &GpuDevice, color: GpuTextureId, normal: GpuTextureId) -> TextureStore {
    app.run_frame(FrameExecution::RenderOnly);
    let mut graph = RhiRenderGraph::new(SIZE, SIZE);
    graph.import_texture(FRAME_TARGET_GRAPH_OUTPUT, color);
    graph.import_texture(SPRITE_NORMAL_TARGET, normal);
    if app.world.get_resource::<LightActive2D>().is_some() {
        acacia_light2d::frame_prep::prepare_lights_2d(&mut app.world, None);
        acacia_render::engine::run_feature_passes(
            &AcaciaSpritesFeature::with_target("sprite_color"),
            &mut graph,
            &app.world,
        );
        acacia_render::engine::run_feature_passes(&AcaciaLightRenderFeature2D::default(), &mut graph, &app.world);
    } else {
        acacia_render::engine::run_feature_passes(&AcaciaSpritesFeature::default(), &mut graph, &app.world);
    }
    graph.set_output(FRAME_TARGET_GRAPH_OUTPUT);
    let mut textures = app.world.remove_resource::<TextureStore>().unwrap();
    graph
        .execute_with_world(
            gpu,
            &mut acacia_gpu::TexturePool::new(),
            &mut acacia_gpu::BufferPool::new(),
            &mut textures,
            &mut acacia_gpu::BufferStore::new(),
            &acacia_gpu::PipelineCache::new(),
            &acacia_gpu::BindGroupStore::new(),
            &acacia_gpu::SamplerCache::new(),
            &app.world,
        )
        .expect("draw Terrain2D through the production painter");
    textures
}

#[test]
fn terrain2d_square_draws_fill_below_its_top_edge() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, color, normal) = fixture(&gpu, false, [255, 255, 128, 255], false);
    let textures = draw(&mut app, &gpu, color, normal);
    let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
        &gpu,
        textures.texture(color).unwrap(),
        SIZE,
        SIZE,
    ));
    for (x, y, expected) in [(32, 32, [0, 0, 255, 255]), (32, 18, [255, 0, 0, 255])] {
        let start = ((y * SIZE + x) * 4) as usize;
        assert_eq!(&pixels[start..start + 4], &expected, "pixel ({x}, {y})");
    }
}

fn read_normal(gpu: &GpuDevice, texture: &acacia_gpu::api::Texture, x: u32, y: u32) -> [f32; 4] {
    let staging = gpu
        .create_buffer(&BufferDescriptor::labeled(
            "terrain2d.normal_readback",
            u64::from(COPY_BYTES_PER_ROW_ALIGNMENT),
            BufferUsages::COPY_DST | BufferUsages::MAP_READ,
        ))
        .unwrap();
    let mut encoder = gpu.create_command_encoder(&CommandEncoderDescriptor {
        label: Some("terrain2d.normal_readback"),
    });
    encoder.copy_texture_to_buffer(
        TexelCopyTextureInfo {
            texture,
            mip_level: 0,
            origin: Origin3d { x, y, z: 0 },
            aspect: TextureAspect::All,
        },
        TexelCopyBufferInfo {
            buffer: &staging,
            layout: BufferDataLayout {
                offset: 0,
                bytes_per_row: Some(COPY_BYTES_PER_ROW_ALIGNMENT),
                rows_per_image: Some(1),
            },
        },
        Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
    );
    let submission = gpu.submit(encoder.finish()).unwrap();
    let bytes = pollster::block_on(gpu.read_buffer(&staging, 0..8, Some(submission))).unwrap();
    std::array::from_fn(|channel| {
        half::f16::from_bits(u16::from_le_bytes([bytes[channel * 2], bytes[channel * 2 + 1]])).to_f32()
    })
}

#[test]
fn terrain2d_lit_target_uses_the_normal_map() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let diagonal = std::f32::consts::FRAC_1_SQRT_2;
    for (rgba, reflected, fill, edge) in [
        (
            [255, 255, 128, 255],
            false,
            [diagonal, diagonal, 0.0, 0.0],
            [-diagonal, diagonal, 0.0, 0.0],
        ),
        ([128, 128, 255, 255], true, [0.0, 0.0, -1.0, 0.0], [0.0, 0.0, -1.0, 0.0]),
    ] {
        let (mut app, color, normal) = fixture(&gpu, true, rgba, reflected);
        let textures = draw(&mut app, &gpu, color, normal);
        let normal = textures.texture(normal).unwrap();
        for (x, y, expected) in [(32, 32, fill), (32, 18, edge)] {
            let actual = read_normal(&gpu, normal, x, y);
            for (actual, expected) in actual.into_iter().zip(expected) {
                assert!(
                    (actual - expected).abs() < 0.02,
                    "normal pixel ({x}, {y}): channel {actual}, expected {expected}"
                );
            }
        }
    }
}

#[test]
fn terrain2d_lit_target_writes_sort_layer_in_normal_alpha() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let (mut app, color, normal) = fixture(&gpu, true, [128, 128, 255, 255], false);
    let mut terrain_entity = None;
    app.world
        .query_each::<(acacia_core::Entity, &Terrain2D), acacia_ecs::Active, ()>(|(entity, _)| {
            terrain_entity = Some(entity);
        });
    let terrain_entity = terrain_entity.expect("terrain entity");
    app.world
        .get_component_mut::<Terrain2D>(terrain_entity)
        .expect("terrain component")
        .set_sort_layer(acacia_app::SortLayer::new(3));
    let textures = draw(&mut app, &gpu, color, normal);
    let normal_tex = textures.texture(normal).unwrap();
    for (x, y) in [(32, 32), (32, 18)] {
        let actual = read_normal(&gpu, normal_tex, x, y);
        assert_eq!(
            actual[3], 3.0,
            "lit Terrain2D pixel ({x}, {y}) must write sort_layer 3.0 in normal.a, got {}",
            actual[3]
        );
    }
}

#[test]
fn terrain2d_lit_color_respects_target_sort_layers() {
    use acacia_app::SortLayer;
    use acacia_light2d::AmbientLight;

    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };

    let render_with_target = |target_layer: u8| {
        let (mut app, color, normal) = fixture(&gpu, true, [128, 128, 255, 255], false);
        let mut terrain_entity = None;
        app.world
            .query_each::<(acacia_core::Entity, &Terrain2D), acacia_ecs::Active, ()>(|(entity, _)| {
                terrain_entity = Some(entity);
            });
        let terrain_entity = terrain_entity.expect("terrain entity");
        app.world
            .get_component_mut::<Terrain2D>(terrain_entity)
            .expect("terrain component")
            .set_sort_layer(SortLayer::new(3));
        let light = app.world.spawn();
        app.world.add_component(
            light,
            AmbientLight::default()
                .with_intensity(1.0)
                .unwrap()
                .with_target_sort_layers(vec![SortLayer::new(target_layer)]),
        );
        let textures = draw(&mut app, &gpu, color, normal);
        pollster::block_on(acacia_gpu::read_texture_rgba8(
            &gpu,
            textures.texture(color).unwrap(),
            SIZE,
            SIZE,
        ))
    };

    let px = |buf: &[u8], x: u32, y: u32| -> [u8; 4] {
        let start = ((y * SIZE + x) * 4) as usize;
        buf[start..start + 4].try_into().unwrap()
    };

    let lit_3 = render_with_target(3);
    assert!(
        px(&lit_3, 32, 32)[2] > 180 && px(&lit_3, 32, 32)[0] == 0,
        "layer-3 Terrain2D fill must be lit blue by layer-3 light: got {:?}",
        px(&lit_3, 32, 32)
    );
    assert!(
        px(&lit_3, 32, 18)[0] > 180 && px(&lit_3, 32, 18)[2] == 0,
        "layer-3 Terrain2D edge must be lit red by layer-3 light: got {:?}",
        px(&lit_3, 32, 18)
    );

    let lit_5 = render_with_target(5);
    assert_eq!(
        px(&lit_5, 32, 32),
        [0, 0, 0, 255],
        "layer-3 Terrain2D fill must stay dark under layer-5 light"
    );
    assert_eq!(
        px(&lit_5, 32, 18),
        [0, 0, 0, 255],
        "layer-3 Terrain2D edge must stay dark under layer-5 light"
    );
}
