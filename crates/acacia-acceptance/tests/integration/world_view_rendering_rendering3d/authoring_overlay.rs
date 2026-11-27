use acacia_editor_test_support::world_view::at;
use acacia_rendering_editor::viewport::test_support::authoring_overlay::lit_renderer;
use acacia_rendering_editor::viewport::test_support::authoring_overlay::painted;
use glam::Vec3;

#[test]
fn selecting_a_guided_node_paints_the_overlay_again() {
    let (mut r, _) = lit_renderer();
    let first = painted(&mut r);

    r.set_selection(Some("light".to_string()));
    let selected = painted(&mut r);

    assert_ne!(selected.revision, first.revision);
}

#[test]
fn moving_a_guided_light_paints_the_overlay_again() {
    let (mut r, light) = lit_renderer();
    let first = painted(&mut r);

    r.app
        .world
        .add_component(light, at(Vec3::new(0.25, 0.0, 0.0)));
    let moved = painted(&mut r);

    assert_ne!(moved.revision, first.revision);
}
