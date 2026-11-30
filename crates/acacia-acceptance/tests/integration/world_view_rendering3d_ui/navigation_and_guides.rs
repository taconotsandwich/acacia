use acacia_editor_test_support::ui_fixtures::world_space_canvas;
use acacia_editor_test_support::world_view::at;
use acacia_rendering_editor::viewport::ViewportRenderer;
use glam::Vec3;

#[test]
fn pick_node_at_selects_world_space_canvas3d() {
    crate::initialize_editor_registry();
    let mut renderer = ViewportRenderer::new(256, 256);
    let entity = renderer.app.world.spawn();
    renderer.app.world.add_component(entity, at(Vec3::ZERO));
    renderer
        .app
        .world
        .add_component(entity, world_space_canvas(entity, [2.0, 2.0], 0));
    renderer
        .entity_to_node
        .insert(entity, "canvas-node".to_string());

    assert_eq!(
        renderer.pick_node_at(128.0, 128.0).as_deref(),
        Some("canvas-node")
    );
}
