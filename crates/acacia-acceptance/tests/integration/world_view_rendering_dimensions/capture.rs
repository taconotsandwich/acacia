use acacia_ecs::GlobalTransform3D;
use acacia_editor_test_support::rendering2d_fixtures::loaded_sprite_2d;
use acacia_render3d::Camera3D;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::test_support::capture::counter_sprite;
use acacia_rendering_editor::viewport::test_support::runtime_ui::spawn_sprite_node;
use glam::Vec2;

/// The prepared sprite count is the frame's, as the profiler's timings are:
/// each output the frame renders prepares the sprites its camera sees, and
/// the count sums them rather than keeping the output prepared last.
#[cfg(feature = "acacia-rendering2d")]
#[test]
fn prepared_sprites_sum_every_output_of_the_frame() {
    crate::initialize_editor_registry();
    let Some(gpu) = acacia_rendering_editor::viewport_world::shared_test_gpu() else {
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
