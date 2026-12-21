use acacia_ecs::WorldTransform2D;
use acacia_editor_test_support::ui_fixtures::world_space_canvas;
use acacia_rendering_editor::viewport::ViewportRenderer;
use glam::Vec2;

#[cfg(feature = "acacia-rendering2d")]
#[test]
fn pick_2d_world_space_canvas_returns_node_without_camera2d() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(256, 256);
    let placement = r.app.world.spawn();
    r.app.world.add_component(
        placement,
        acacia_ecs::Transform2D::identity()
            .with_local_position(Vec2::ZERO)
            .with_local_rotation(0.0)
            .with_local_scale(Vec2::ONE)
            .to_world(),
    );
    let entity = r.app.world.spawn();
    r.app
        .world
        .add_component(entity, world_space_canvas(placement, [2.0, 2.0], 0));
    r.entity_to_node.insert(entity, "canvas".to_string());

    assert!(
        r.has_2d_editor_surface(),
        "a General world-space canvas with a 2D placement should use the 2D editor viewport path"
    );
    r.configure_editor_camera_2d();
    assert_eq!(r.pick_node_at(128.0, 128.0).as_deref(), Some("canvas"));
}
