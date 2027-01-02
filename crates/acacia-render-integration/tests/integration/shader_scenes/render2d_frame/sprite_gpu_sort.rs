use super::*;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Color, Vector2, Vector2Int};
use acacia_ecs::RenderLayers;
use acacia_render2d::{
    IsometricProjection, IsometricSort, Sprite, SpriteAlphaEncoding, SpriteInstance, SpriteInstanceBuffer,
    SpriteRenderer, YSort, collect_sprites,
};
use acacia_tilemap::engine::tilemap2d::Tilemap2DHandles;

fn render_and_readback(
    app: &mut App,
    gpu: &GpuDevice,
    output: acacia_gpu::GpuTextureId,
) -> (Vec<u8>, Vec<SpriteInstance>) {
    app.world.insert_resource(FrameTarget::imported(
        FrameTargetKind::Swapchain,
        output,
        SIZE,
        SIZE,
        TextureFormat::Rgba8UnormSrgb,
    ));
    app.run_frame(FrameExecution::RenderOnly);

    let mut graph = RhiRenderGraph::new(SIZE, SIZE);
    graph.import_texture(FRAME_TARGET_GRAPH_OUTPUT, output);
    acacia_render::engine::run_feature_passes(&AcaciaSpritesFeature::default(), &mut graph, &app.world);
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
        .expect("submit GPU-driven 2D sprite graph");

    let pixels = pollster::block_on(acacia_gpu::read_texture_rgba8(
        gpu,
        textures.texture(output).unwrap(),
        SIZE,
        SIZE,
    ));
    app.world.insert_resource(textures);

    let inst_buf = app.world.resource::<SpriteInstanceBuffer>();
    let instances = if let Some(buffer) = inst_buf.buffer() {
        let cap = inst_buf.capacity();
        let byte_len = (cap * std::mem::size_of::<SpriteInstance>()) as u64;
        let bytes = pollster::block_on(gpu.read_buffer(buffer, 0..byte_len, None)).unwrap();
        bytemuck::cast_slice::<u8, SpriteInstance>(&bytes).to_vec()
    } else {
        Vec::new()
    };
    (pixels, instances)
}

fn atlas_with_alpha(
    app: &mut App,
    gpu: &GpuDevice,
    texel: [u8; 4],
    alpha_mode: SpriteAlphaEncoding,
) -> Handle<TextureAtlas> {
    let base = atlas(app, gpu, texel);
    let inner = base.get().unwrap();
    loaded(acacia_render2d::engine::texture_atlas_from_data(
        acacia_render2d::engine::TextureAtlasData {
            gpu_texture: acacia_render2d::engine::atlas_gpu_texture(&inner),
            width: inner.width(),
            height: inner.height(),
            alpha_mode,
            ..Default::default()
        },
    ))
}

fn sprite_of(atlas: Handle<TextureAtlas>, side: f32) -> Handle<Sprite> {
    loaded(acacia_render2d::engine::sprite_from_atlas(
        atlas,
        Rect::from_min_max(Vector2::ZERO, Vector2::splat(side)),
        Vec2::splat(0.5),
        1.0,
    ))
}

#[test]
fn gpu_cull_sort_and_pack_matches_cpu_reference_order_on_readback() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut app = render2d_app(&gpu, RENDER2D_REGISTRIES, AcaciaRenderer::new());
    app.world.register_component::<YSort>("YSort");
    app.world.register_component::<IsometricSort>("IsometricSort");
    app.world.register_component::<RenderLayers>("RenderLayers");
    app.world.insert_resource(IsometricProjection::from_angle_degrees(30.0));

    let camera = app.world.spawn();
    app.world.add_component(
        camera,
        Camera2D::default().with_culling_mask(acacia_app::RenderLayerMask::new(RenderLayers::DEFAULT.0)),
    );
    app.world.add_component(camera, WorldTransform2D::default());

    let atlas_red = atlas_with_alpha(&mut app, &gpu, [255, 0, 0, 255], SpriteAlphaEncoding::Premultiplied);
    let atlas_green = atlas_with_alpha(&mut app, &gpu, [0, 255, 0, 255], SpriteAlphaEncoding::Straight);
    let atlas_blue = atlas_with_alpha(&mut app, &gpu, [0, 0, 255, 255], SpriteAlphaEncoding::Premultiplied);

    let red = sprite_of(atlas_red, 16.0);
    let green = sprite_of(atlas_green, 16.0);
    let blue = sprite_of(atlas_blue, 16.0);

    struct SpriteSpec<'a> {
        handle: &'a Handle<Sprite>,
        pos: Vec2,
        layer: u8,
        order: i16,
        alpha: f32,
        ysort: bool,
        iso: bool,
        visible: bool,
        mask: u32,
    }
    let spec = |handle, pos, layer, order, alpha, ysort, iso, visible, mask| SpriteSpec {
        handle,
        pos,
        layer,
        order,
        alpha,
        ysort,
        iso,
        visible,
        mask,
    };

    // Spawn sprites in intentionally scrambled order exercising:
    // - layer ordering (0, 1, 2)
    // - sort order (-4, 0, +4)
    // - YSort sub-unit depths
    // - IsometricSort projection
    // - opaque vs translucent tie break
    // - identical key tie break by Entity
    // - off-screen viewport culling, hidden flag, and RenderLayers masking
    let specs = [
        spec(&blue, Vec2::new(0.0, 0.0), 2, 0, 1.0, false, false, true, 1),
        spec(&red, Vec2::new(-10.0, 5.2), 1, 0, 1.0, true, false, true, 1),
        spec(&green, Vec2::new(-10.0, 4.9), 1, 0, 1.0, true, false, true, 1),
        spec(&blue, Vec2::new(10.0, 2.0), 1, 0, 1.0, false, true, true, 1),
        spec(&red, Vec2::new(12.0, 6.0), 1, 0, 1.0, false, true, true, 1),
        spec(&green, Vec2::new(0.0, -8.0), 0, 4, 0.6, false, false, true, 1),
        spec(&red, Vec2::new(0.0, -8.0), 0, 4, 1.0, false, false, true, 1),
        spec(&blue, Vec2::new(4.0, 4.0), 0, -4, 1.0, false, false, true, 1),
        spec(&blue, Vec2::new(4.0, 4.0), 0, -4, 1.0, false, false, true, 1),
        // Culled: outside viewport, hidden, or wrong render layer.
        spec(&red, Vec2::new(500.0, 0.0), 1, 0, 1.0, false, false, true, 1),
        spec(&green, Vec2::new(0.0, 0.0), 1, 0, 1.0, false, false, false, 1),
        spec(&blue, Vec2::new(0.0, 0.0), 1, 0, 1.0, false, false, true, 1 << 2),
    ];

    for item in specs {
        let entity = app.world.spawn();
        let renderer = acacia_render2d::engine::sprite_renderer_from_handle(item.handle.clone())
            .with_sort_layer(SortLayer::new(item.layer))
            .with_sort_order(SortOrder::new(item.order))
            .with_visible(item.visible)
            .with_color(Color::new(1.0, 1.0, 1.0, item.alpha));
        app.world.add_component(entity, renderer);
        app.world.add_component(
            entity,
            acacia_ecs::Transform2D::identity()
                .with_local_position(item.pos.to_script())
                .to_world(),
        );
        if item.ysort {
            app.world.add_component(entity, YSort);
        }
        if item.iso {
            app.world.add_component(entity, IsometricSort);
        }
        if item.mask != RenderLayers::DEFAULT.0 {
            app.world.add_component(entity, RenderLayers(item.mask));
        }
    }

    let output = texture(
        &gpu,
        &mut app.world.resource_mut::<TextureStore>(),
        TextureFormat::Rgba8UnormSrgb,
    );
    let (pixels, gpu_instances) = render_and_readback(&mut app, &gpu, output);

    // Compare packed GPU sorted instances against the CPU reference sort order.
    let cpu = collect_sprites(&app.world);
    assert_eq!(cpu.sprites.len(), 9, "3 of 12 sprites must be culled");
    assert!(gpu_instances.len() >= cpu.sprites.len());

    for (i, expected) in cpu.sprites.iter().enumerate() {
        let got = gpu_instances[i];
        assert_eq!(
            got.affine2_row0, expected.instance.affine2_row0,
            "sorted slot {i}: affine row0 mismatch"
        );
        assert_eq!(
            got.affine2_row1, expected.instance.affine2_row1,
            "sorted slot {i}: affine row1 mismatch"
        );
        assert_eq!(
            got.region_uv, expected.instance.region_uv,
            "sorted slot {i}: region_uv mismatch"
        );
        assert_eq!(got.pivot, expected.instance.pivot, "sorted slot {i}: pivot mismatch");
        assert_eq!(got.color, expected.instance.color, "sorted slot {i}: color mismatch");
        assert_eq!(
            got.flags_atlas, expected.instance.flags_atlas,
            "sorted slot {i}: flags_atlas mismatch"
        );
        assert_eq!(got.fill, expected.instance.fill, "sorted slot {i}: fill mismatch");
    }

    // Center pixel (32, 32) is covered by layer-2 blue sprite at (0, 0).
    let center = ((32 * SIZE + 32) * 4) as usize;
    assert_eq!(&pixels[center..center + 4], &[0, 0, 255, 255]);

    // YSort pixel at (-10, 5): world (-10, 5) -> pixel (22, 27). Green (y=4.9)
    // is lower than red (y=5.2), so green draws on top of red.
    let ysort_px = ((27 * SIZE + 22) * 4) as usize;
    assert_eq!(&pixels[ysort_px..ysort_px + 4], &[0, 255, 0, 255]);
}

#[test]
fn gpu_sprites_interleave_with_tilemap_contributor_at_sort_boundaries_and_ties() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut app = render2d_app(&gpu, RENDER2D_REGISTRIES, AcaciaRenderer::new());
    let camera = app.world.spawn();
    app.world.add_component(camera, Camera2D::default());
    app.world.add_component(camera, WorldTransform2D::default());

    // White 64x64 tilemap covering the whole screen at sort_layer = 1, order = 0.
    let tile_atlas = white_atlas(&mut app, &gpu);
    let tileset = loaded(acacia_tilemap::engine::tilemap2d::new_tileset_2d(
        tile_atlas,
        UVec2::splat(SIZE),
        vec![TileDef2D::from_rect(Rect::from_min_max(
            Vector2::ZERO,
            Vector2::splat(SIZE as f32),
        ))],
    ));
    let mut tilemap = Tilemap2D::default()
        .with_tileset_handle(tileset)
        .with_tile_data_handle(Handle::<TileData2D>::new(AssetId::new()))
        .with_sort_layer(SortLayer::new(1));
    tilemap.set_tile(Vector2Int::new(0, 0), TileCell2D::new(0)).unwrap();
    app.world.register_component::<Tilemap2D>("Tilemap2D");
    let tile_entity = app.world.spawn();
    app.world.add_component(tile_entity, tilemap);
    app.world.add_component(
        tile_entity,
        acacia_ecs::Transform2D::identity()
            .with_local_position(Vector2::splat(-32.0))
            .to_world(),
    );

    let red = sprite_of(atlas(&mut app, &gpu, [255, 0, 0, 255]), 16.0);
    let green = sprite_of(atlas(&mut app, &gpu, [0, 255, 0, 255]), 16.0);
    let blue = sprite_of(atlas(&mut app, &gpu, [0, 0, 255, 255]), 16.0);

    // Behind tilemap (layer 0): occluded by the white tilemap.
    let behind = app.world.spawn();
    app.world.add_component(
        behind,
        acacia_render2d::engine::sprite_renderer_from_handle(red)
            .with_sort_layer(SortLayer::new(0))
            .with_sort_order(SortOrder::new(0)),
    );
    app.world.add_component(
        behind,
        acacia_ecs::Transform2D::identity()
            .with_local_position(Vector2::new(-20.0, 0.0))
            .to_world(),
    );
    // Tied with tilemap (layer 1, order 0): contributor draws before sprites on tie,
    // so green paints ON TOP of the white tilemap.
    let tied = app.world.spawn();
    app.world.add_component(
        tied,
        acacia_render2d::engine::sprite_renderer_from_handle(green)
            .with_sort_layer(SortLayer::new(1))
            .with_sort_order(SortOrder::new(0)),
    );
    app.world.add_component(
        tied,
        acacia_ecs::Transform2D::identity()
            .with_local_position(Vector2::new(0.0, 0.0))
            .to_world(),
    );
    // In front of tilemap (layer 2): paints ON TOP of the white tilemap.
    let front = app.world.spawn();
    app.world.add_component(
        front,
        acacia_render2d::engine::sprite_renderer_from_handle(blue)
            .with_sort_layer(SortLayer::new(2))
            .with_sort_order(SortOrder::new(0)),
    );
    app.world.add_component(
        front,
        acacia_ecs::Transform2D::identity()
            .with_local_position(Vector2::new(20.0, 0.0))
            .to_world(),
    );

    let output = texture(
        &gpu,
        &mut app.world.resource_mut::<TextureStore>(),
        TextureFormat::Rgba8UnormSrgb,
    );
    let (pixels, _) = render_and_readback(&mut app, &gpu, output);

    let px = |x: u32, y: u32| -> &[u8] {
        let i = ((y * SIZE + x) * 4) as usize;
        &pixels[i..i + 4]
    };
    // (-20, 0) -> pixel (12, 32): occluded by white tilemap.
    assert_eq!(px(12, 32), &[255, 255, 255, 255]);
    // (0, 0) -> pixel (32, 32): tied green sprite draws over tilemap.
    assert_eq!(px(32, 32), &[0, 255, 0, 255]);
    // (20, 0) -> pixel (52, 32): layer-2 blue sprite draws over tilemap.
    assert_eq!(px(52, 32), &[0, 0, 255, 255]);
}

#[test]
fn panning_and_moving_subset_updates_gpu_table_incrementally() {
    let Some(gpu) = acacia_gpu::test_helpers::try_init_gpu() else {
        return;
    };
    let mut app = render2d_app(&gpu, RENDER2D_REGISTRIES, AcaciaRenderer::new());
    let camera = app.world.spawn();
    app.world.add_component(camera, Camera2D::default());
    app.world.add_component(camera, WorldTransform2D::default());

    let red = sprite_of(atlas(&mut app, &gpu, [255, 0, 0, 255]), 16.0);
    let blue = sprite_of(atlas(&mut app, &gpu, [0, 0, 255, 255]), 16.0);

    let stationary = app.world.spawn();
    app.world
        .add_component(stationary, acacia_render2d::engine::sprite_renderer_from_handle(red));
    app.world.add_component(stationary, WorldTransform2D::default());

    let distant = app.world.spawn();
    app.world
        .add_component(distant, acacia_render2d::engine::sprite_renderer_from_handle(blue));
    app.world.add_component(
        distant,
        acacia_ecs::Transform2D::identity()
            .with_local_position(Vector2::new(200.0, 0.0))
            .to_world(),
    );

    let output = texture(
        &gpu,
        &mut app.world.resource_mut::<TextureStore>(),
        TextureFormat::Rgba8UnormSrgb,
    );

    // Frame 1: camera at origin sees only stationary red sprite.
    let (pixels1, instances1) = render_and_readback(&mut app, &gpu, output);
    let center = ((32 * SIZE + 32) * 4) as usize;
    assert_eq!(&pixels1[center..center + 4], &[255, 0, 0, 255]);
    assert_eq!(instances1[0].affine2_row0[2], 0.0);

    // Frame 2: pan camera to (200, 0) without touching any sprite.
    let mut wt = app.world.get_component_mut::<WorldTransform2D>(camera).unwrap();
    *wt = acacia_ecs::engine::world_transform_2d(Vec2::new(200.0, 0.0), wt.rotation(), wt.scale().to_glam());
    let (pixels2, instances2) = render_and_readback(&mut app, &gpu, output);
    assert_eq!(&pixels2[center..center + 4], &[0, 0, 255, 255]);
    assert_eq!(instances2[0].affine2_row0[2], 200.0);

    // Frame 3: move stationary sprite into the panned view at (200, 0) with higher order.
    let mut wt = app.world.get_component_mut::<WorldTransform2D>(stationary).unwrap();
    *wt = acacia_ecs::engine::world_transform_2d(Vec2::new(200.0, 0.0), wt.rotation(), wt.scale().to_glam());
    app.world
        .get_component_mut::<SpriteRenderer>(stationary)
        .unwrap()
        .set_sort_order(SortOrder::new(5));
    let (pixels3, instances3) = render_and_readback(&mut app, &gpu, output);
    assert_eq!(&pixels3[center..center + 4], &[255, 0, 0, 255]);
    assert_eq!(instances3[0].affine2_row0[2], 200.0);
    assert_eq!(instances3[1].affine2_row0[2], 200.0);
}
