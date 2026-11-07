use std::time::Duration;

use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_render::CameraClearMode;
use acacia_render3d::Camera3D;

use super::*;

#[test]
fn gpu_target_rendering_does_not_start_cpu_readback() {
    let Some(gpu) = crate::viewport_world::shared_test_gpu() else {
        return;
    };
    let mut renderer = ViewportRenderer::new_with_gpu(32, 16, gpu);
    let first = renderer.target.clone();
    renderer
        .render_to_target(ViewportSurfaceKind::RuntimeGameView, first.clone())
        .unwrap();
    assert_eq!((first.width, first.height), (32, 16));
    assert!(!renderer.has_pending_readback());
    assert_eq!(renderer.completed_readbacks, 0);

    renderer.resize(64, 32);
    let resized = renderer.target.clone();
    renderer
        .render_to_target(ViewportSurfaceKind::RuntimeGameView, resized.clone())
        .unwrap();
    assert_eq!((resized.width, resized.height), (64, 32));
    assert_ne!(resized.texture, first.texture);
    assert!(!renderer.has_pending_readback());
    assert_eq!(renderer.completed_readbacks, 0);

    let pixels = renderer
        .capture_frame(
            ViewportSurfaceKind::RuntimeGameView,
            crate::render_coordinator::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();
    assert_eq!(pixels.len(), 64 * 32 * 4);
    assert_eq!(renderer.completed_readbacks, 1);
}

#[test]
fn explicit_capture_drains_the_previous_frame_before_reading_current_pixels() {
    let mut renderer = ViewportRenderer::new(64, 64);
    assert!(
        renderer.gpu_ready(),
        "current-frame capture requires a GPU adapter"
    );
    let camera = renderer.app.world.spawn();
    renderer.app.world.add_component(
        camera,
        Camera3D {
            clear_mode: CameraClearMode::SolidColor,
            clear_color: [1.0, 0.0, 0.0, 1.0],
            ..Default::default()
        },
    );
    renderer
        .app
        .world
        .add_component(camera, GlobalTransform3D::default());
    renderer.render_runtime();
    assert!(renderer.has_pending_readback());
    renderer
        .app
        .world
        .get_component_mut::<Camera3D>(camera)
        .unwrap()
        .clear_color = [0.0, 1.0, 0.0, 1.0];
    let green = renderer
        .capture_frame(
            ViewportSurfaceKind::RuntimeGameView,
            crate::render_coordinator::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();
    assert_eq!(green.len(), 64 * 64 * 4);
    assert!(
        green
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel[1] > pixel[0]),
        "capture must not return the pending red frame"
    );
    assert!(!renderer.has_pending_readback());
    assert_eq!(renderer.completed_readbacks, 2);
    renderer
        .app
        .world
        .get_component_mut::<Camera3D>(camera)
        .unwrap()
        .clear_color = [0.0, 0.0, 1.0, 1.0];
    let blue = renderer
        .capture_frame(
            ViewportSurfaceKind::RuntimeGameView,
            crate::render_coordinator::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();
    assert!(
        blue.as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| pixel[2] > pixel[1])
    );
    assert_eq!(renderer.completed_readbacks, 3);
}

#[test]
fn expired_capture_does_not_render_or_return_the_cached_frame() {
    let mut renderer = ViewportRenderer::new(8, 8);
    renderer.last_frame = vec![123; 8 * 8 * 4];
    let previous = renderer.last_frame.clone();
    let error = renderer
        .capture_frame(ViewportSurfaceKind::EditorWorld, Duration::ZERO)
        .unwrap_err();
    assert!(error.contains("timeout"));
    assert_eq!(renderer.last_frame, previous);
    assert_eq!(renderer.completed_readbacks, 0);
    assert!(!renderer.has_pending_readback());
}

#[test]
fn failed_or_unavailable_renderers_cannot_report_cached_pixels_as_a_capture() {
    let mut renderer = ViewportRenderer::new(8, 8);
    renderer.last_frame = vec![123; 8 * 8 * 4];
    renderer.poisoned = true;
    let error = renderer
        .capture_frame(
            ViewportSurfaceKind::EditorWorld,
            crate::render_coordinator::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap_err();
    assert!(error.contains("engine failure"));
    renderer.poisoned = false;
    for state in [ViewportGpuState::Unavailable, ViewportGpuState::Lost] {
        renderer.gpu_state = state;
        let error = renderer
            .capture_frame(
                ViewportSurfaceKind::EditorWorld,
                crate::render_coordinator::TEST_CAPTURE_TIMEOUT,
            )
            .unwrap_err();
        assert!(error.contains("GPU device"));
        assert_eq!(renderer.completed_readbacks, 0);
    }
}

#[cfg(feature = "editor-package-acacia-rendering2d")]
#[test]
fn startup_stats_decide_as_the_full_walk_does() {
    use crate::render_coordinator::viewport_needs_startup_render;

    let mut renderer = ViewportRenderer::new(32, 32);
    let decides_alike = |renderer: &ViewportRenderer| {
        viewport_needs_startup_render(&renderer.startup_stats())
            == viewport_needs_startup_render(&renderer.debug_stats())
    };
    assert!(decides_alike(&renderer));
    let mut node = node_2d(Uuid::new_v4(), [0.0, 0.0]);
    let mut fields = acacia_binary::Table::new();
    fields.insert(
        "Sprite".into(),
        acacia_binary::Value::String(AssetId::new().to_string()),
    );
    node.components
        .insert("SpriteRenderer".into(), acacia_binary::Value::Table(fields));
    renderer.reload_world(&test_world(vec![node])).unwrap();
    let stats = renderer.startup_stats();
    assert_eq!((stats.asset_preload_sprites, stats.asset_failed), (1, 1));
    assert_eq!(
        stats.sprite_renderers, 0,
        "a failed sprite settles the answer before any sprite is walked"
    );
    assert!(decides_alike(&renderer));
}

#[cfg(feature = "editor-package-acacia-rendering2d")]
#[test]
fn missing_authored_sprite_cannot_produce_a_successful_background_capture() {
    let mut renderer = ViewportRenderer::new(32, 32);
    assert!(renderer.gpu_ready(), "capture requires a GPU adapter");
    let mut node = node_2d(Uuid::new_v4(), [0.0, 0.0]);
    let sprite_id = AssetId::new();
    let mut fields = acacia_binary::Table::new();
    fields.insert(
        "Sprite".into(),
        acacia_binary::Value::String(sprite_id.to_string()),
    );
    node.components
        .insert("SpriteRenderer".into(), acacia_binary::Value::Table(fields));
    let world = test_world(vec![node]);
    renderer.reload_world(&world).unwrap();
    let stats = renderer.debug_stats();
    assert_eq!(stats.asset_preload_sprites, 1);
    assert_eq!(stats.asset_failed, 1);
    let error = renderer
        .capture_frame(
            ViewportSurfaceKind::EditorWorld,
            crate::render_coordinator::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap_err();
    assert!(
        error.contains("unresolved runtime asset dependencies"),
        "{error}"
    );
    assert!(error.contains("sprites=1"), "{error}");
    assert!(error.contains("failed=1"), "{error}");
    assert_eq!(renderer.completed_readbacks, 0);
    assert!(!renderer.has_pending_readback());

    // A viewport without a loader must report the same authored dependency as
    // missing instead of treating the absence of load-state entries as ready.
    renderer
        .app
        .world
        .remove_resource::<acacia_loader::AssetServer>();
    renderer.reload_world(&world).unwrap();
    let error = renderer
        .capture_frame(
            ViewportSurfaceKind::EditorWorld,
            crate::render_coordinator::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap_err();
    assert!(error.contains("sprites=1"), "{error}");
    assert!(error.contains("missing=1"), "{error}");
    assert_eq!(renderer.completed_readbacks, 0);
    assert!(!renderer.has_pending_readback());
}

/// The editor frame renders from the editor camera alone. A world camera
/// that outranks it, including one that appears after the world loaded,
/// stays out of the editor frame.
#[test]
fn editor_frame_renders_only_the_editor_camera() {
    let Some(gpu) = crate::viewport_world::shared_test_gpu() else {
        return;
    };
    let mut renderer = ViewportRenderer::new_with_gpu(64, 64, gpu);
    let camera = renderer.app.world.spawn();
    renderer.app.world.add_component(
        camera,
        Camera3D {
            priority: 2000,
            clear_mode: CameraClearMode::SolidColor,
            clear_color: [1.0, 0.0, 0.0, 1.0],
            ..Default::default()
        },
    );
    renderer
        .app
        .world
        .add_component(camera, GlobalTransform3D::default());

    let pixels = renderer
        .capture_frame(
            ViewportSurfaceKind::EditorWorld,
            crate::render_coordinator::TEST_CAPTURE_TIMEOUT,
        )
        .unwrap();

    assert!(
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| !(pixel[0] > 200 && pixel[1] < 50 && pixel[2] < 50)),
        "the world camera must not draw into the editor frame"
    );
}

#[cfg(feature = "editor-package-acacia-rendering2d")]
fn counter_atlas(renderer: &mut ViewportRenderer) -> Handle<acacia_render2d::TextureAtlas> {
    use acacia_gpu::{
        Extent3d, TextureDescriptor, TextureDimension, TextureFormat, TextureStore, TextureUsages,
    };
    let gpu = renderer
        .app
        .world
        .get_resource::<acacia_gpu::GpuDevice>()
        .unwrap()
        .clone();
    let texture = renderer.app.world.resource_mut::<TextureStore>().create(
        &gpu,
        &TextureDescriptor {
            label: "profiler counter atlas",
            size: Extent3d {
                width: 256,
                height: 256,
                depth_or_array_layers: 1,
            },
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::TEXTURE_BINDING,
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
        },
    );
    let atlas = Handle::new(AssetId::new());
    atlas.set_loading();
    atlas.set_loaded(acacia_render2d::TextureAtlas {
        width: 256,
        height: 256,
        gpu_texture: Some(texture),
        ..Default::default()
    });
    atlas
}

#[cfg(feature = "editor-package-acacia-rendering2d")]
fn counter_sprite(renderer: &mut ViewportRenderer) -> acacia_render2d::SpriteRenderer {
    let sprite = Handle::new(AssetId::new());
    sprite.set_loading();
    sprite.set_loaded(acacia_render2d::Sprite::from_atlas(
        counter_atlas(renderer),
        acacia_render2d::Rect2::new(Vec2::ZERO, Vec2::splat(64.0)),
        Vec2::splat(0.5),
        100.0,
    ));
    acacia_render2d::SpriteRenderer::new(sprite)
}

/// The prepared sprite count is the frame's, as the profiler's timings are:
/// each output the frame renders prepares the sprites its camera sees, and
/// the count sums them rather than keeping the output prepared last.
#[cfg(feature = "editor-package-acacia-rendering2d")]
#[test]
fn prepared_sprites_sum_every_output_of_the_frame() {
    let Some(gpu) = crate::viewport_world::shared_test_gpu() else {
        return;
    };
    let mut renderer = ViewportRenderer::new_with_gpu(32, 32, gpu);
    let sprite =
        || acacia_render2d::SpriteRenderer::new(loaded_sprite_2d(64.0, 100.0, Vec2::splat(0.5)));
    let second_layer = acacia_ecs::RenderLayers(1 << 1);
    let near = counter_sprite(&mut renderer);
    let beside = sprite();
    spawn_sprite_node(&mut renderer, "near", Vec2::ZERO, near);
    spawn_sprite_node(&mut renderer, "beside", Vec2::new(0.05, 0.0), beside);
    let apart = spawn_sprite_node(&mut renderer, "apart", Vec2::ZERO, sprite());
    renderer.app.world.add_component(apart, second_layer);
    // The first camera sees the two sprites on the default layer; the second,
    // drawn last, sees the one on the second layer.
    let mut cameras = Vec::new();
    for (priority, layers) in [(0, acacia_ecs::RenderLayers::DEFAULT), (1, second_layer)] {
        let camera = renderer.app.world.spawn();
        renderer.app.world.add_component(
            camera,
            Camera3D {
                priority,
                culling_mask: layers.0,
                ..Default::default()
            },
        );
        renderer
            .app
            .world
            .add_component(camera, GlobalTransform3D::default());
        cameras.push(camera);
    }

    for _ in 0..2 {
        renderer.render_runtime();
        let stats = renderer.debug_stats();
        assert_eq!(stats.prepared_sprites, 3);
        assert_eq!(stats.prepared_atlases, 3);
        assert_eq!(stats.prepared_placeholder_atlases, 2);
        assert_eq!(stats.prepared_viewable_atlases, 1);
    }
    renderer
        .app
        .world
        .get_component_mut::<Camera3D>(cameras[1])
        .unwrap()
        .culling_mask = acacia_ecs::RenderLayers::DEFAULT.0 | second_layer.0;
    renderer.render_runtime();
    let stats = renderer.debug_stats();
    assert_eq!(stats.prepared_sprites, 5);
    assert_eq!(stats.prepared_atlases, 5);
    assert_eq!(stats.prepared_placeholder_atlases, 3);
    assert_eq!(stats.prepared_viewable_atlases, 2);
}

#[cfg(all(
    feature = "editor-package-acacia-rendering2d",
    feature = "editor-package-acacia-tilemap"
))]
#[test]
fn prepared_tile_counters_sum_outputs_and_reset_each_frame() {
    use acacia_tilemap::{RectInt, TileCell, TileData, TileDef, Tilemap2D, Tileset};
    let Some(gpu) = crate::viewport_world::shared_test_gpu() else {
        return;
    };
    let mut renderer = ViewportRenderer::new_with_gpu(32, 32, gpu);
    renderer
        .app
        .add_plugin(acacia_render2d::InterleavedCamera2DPlugin);
    let atlas = counter_atlas(&mut renderer);
    let tileset = Handle::new(AssetId::new());
    tileset.set_loading();
    tileset.set_loaded(Tileset {
        atlas,
        tile_size: glam::UVec2::splat(16),
        tiles: vec![TileDef::from_rect(acacia_render2d::Rect2::new(
            Vec2::ZERO,
            Vec2::splat(16.0),
        ))],
    });
    let second_layer = acacia_ecs::RenderLayers(1 << 1);
    let mut maps = Vec::new();
    for layers in [
        acacia_ecs::RenderLayers::DEFAULT,
        acacia_ecs::RenderLayers::DEFAULT,
        second_layer,
    ] {
        let mut tilemap = Tilemap2D::empty(
            tileset.clone(),
            Handle::<TileData>::new(AssetId::new()),
            RectInt::default(),
            0,
            0,
        );
        tilemap
            .set_tile(glam::IVec2::new(0, 0), TileCell::new(0))
            .unwrap();
        let entity = renderer.app.world.spawn();
        renderer
            .app
            .world
            .add_component(entity, GlobalTransform2D::default());
        renderer.app.world.add_component(entity, layers);
        renderer.app.world.add_component(entity, tilemap);
        maps.push(entity);
    }
    let mut cameras = Vec::new();
    for (priority, layers) in [(0, acacia_ecs::RenderLayers::DEFAULT), (1, second_layer)] {
        let camera = renderer.app.world.spawn();
        renderer.app.world.add_component(
            camera,
            acacia_render2d::Camera2D {
                priority,
                culling_mask: layers.0,
                ..Default::default()
            },
        );
        renderer
            .app
            .world
            .add_component(camera, GlobalTransform2D::default());
        cameras.push(camera);
    }
    // A 3D output does not draw tile contributions. Its prepared tile data
    // is left over from the last 2D output and must not be counted again.
    let camera = renderer.app.world.spawn();
    renderer.app.world.add_component(
        camera,
        Camera3D {
            priority: 2,
            ..Default::default()
        },
    );
    renderer
        .app
        .world
        .add_component(camera, GlobalTransform3D::default());
    let counters = |stats: crate::viewport_contract::ViewportDebugStats| {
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
        .culling_mask = acacia_ecs::RenderLayers::DEFAULT.0 | second_layer.0;
    renderer.render_runtime();
    assert_eq!(counters(renderer.debug_stats()), [5; 5]);
    for entity in maps {
        renderer.app.world.despawn(entity);
    }
    renderer.render_runtime();
    assert_eq!(counters(renderer.debug_stats()), [0; 5]);
}

mod render_errors;

mod camera_effects;
mod convergence;
