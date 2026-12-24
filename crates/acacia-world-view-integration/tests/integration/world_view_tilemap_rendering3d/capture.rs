use acacia_app::{SortLayer, SortOrder};
use acacia_core::AssetId;
use acacia_core::RectInt;
use acacia_ecs::WorldTransform2D;
use acacia_ecs::WorldTransform3D;
use acacia_loader::Handle;
use acacia_render3d::Camera3D;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::test_support::capture::counter_atlas;
use glam::Vec2;

#[cfg(all(feature = "acacia-rendering2d", feature = "acacia-tilemap"))]
#[test]
fn prepared_tile_counters_sum_outputs_and_reset_each_frame() {
    crate::initialize_editor_registry();
    use acacia_tilemap::{TileCell2D, TileData2D, TileDef2D, Tilemap2D};
    let Some(gpu) = acacia_rendering_editor::viewport_world::shared_test_gpu() else {
        return;
    };
    let mut renderer = ViewportRenderer::new_with_gpu(32, 32, gpu);
    renderer.app.add_plugin(acacia_render2d::InterleavedCamera2DPlugin);
    let atlas = counter_atlas(&mut renderer);
    let tileset = Handle::new(AssetId::new());
    acacia_loader::engine::handle_set_loading(&tileset);
    acacia_loader::engine::handle_set_loaded(
        &tileset,
        acacia_tilemap::engine::tilemap2d::new_tileset_2d(
            atlas,
            glam::UVec2::splat(16),
            vec![TileDef2D::from_rect(acacia_core::Rect::from_min_max(
                Vec2::ZERO,
                Vec2::splat(16.0),
            ))],
        ),
    );
    let second_layer = acacia_ecs::RenderLayers(1 << 1);
    let mut maps = Vec::new();
    for layers in [
        acacia_ecs::RenderLayers::DEFAULT,
        acacia_ecs::RenderLayers::DEFAULT,
        second_layer,
    ] {
        let mut tilemap = Tilemap2D::empty(
            tileset.clone(),
            Handle::<TileData2D>::new(AssetId::new()),
            RectInt::default(),
            SortLayer::new(0),
            SortOrder::new(0),
        );
        tilemap.set_tile(glam::IVec2::new(0, 0), TileCell2D::new(0)).unwrap();
        let entity = renderer.app.world.spawn();
        renderer.app.world.add_component(entity, WorldTransform2D::default());
        renderer.app.world.add_component(entity, layers);
        renderer.app.world.add_component(entity, tilemap);
        maps.push(entity);
    }
    let mut cameras = Vec::new();
    for (priority, layers) in [(0, acacia_ecs::RenderLayers::DEFAULT), (1, second_layer)] {
        let camera = renderer.app.world.spawn();
        renderer.app.world.add_component(
            camera,
            acacia_render2d::Camera2D::default()
                .with_priority(priority)
                .with_culling_mask(layers.0.into()),
        );
        renderer.app.world.add_component(camera, WorldTransform2D::default());
        cameras.push(camera);
    }
    // A 3D output does not draw tile contributions. Its prepared tile data
    // is left over from the last 2D output and must not be counted again.
    let camera = renderer.app.world.spawn();
    renderer
        .app
        .world
        .add_component(camera, Camera3D::default().with_priority(2));
    renderer.app.world.add_component(camera, WorldTransform3D::default());
    let counters = |stats: acacia_editor_host::viewport_contract::ViewportDebugStats| {
        [
            stats.prepared_tilemaps,
            stats.prepared_tile_cells,
            stats.prepared_nonzero_tiles,
            stats.prepared_tile_atlases,
            stats.prepared_tile_viewable_atlases,
        ]
    };
    for _ in 0..2 {
        renderer.render_runtime();
        assert_eq!(counters(renderer.debug_stats()), [3; 5]);
    }
    renderer
        .app
        .world
        .get_component_mut::<acacia_render2d::Camera2D>(cameras[1])
        .unwrap()
        .set_culling_mask((acacia_ecs::RenderLayers::DEFAULT.0 | second_layer.0).into());
    renderer.render_runtime();
    assert_eq!(counters(renderer.debug_stats()), [5; 5]);
    for entity in maps {
        renderer.app.world.despawn(entity);
    }
    renderer.render_runtime();
    assert_eq!(counters(renderer.debug_stats()), [0; 5]);
}
