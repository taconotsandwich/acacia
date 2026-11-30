use acacia_editor_host::viewport_contract::{GizmoLine, GizmoPoint, ToolShape};
use acacia_editor_test_support::world_view::at;
use acacia_light3d::PointLight3D;
use acacia_rendering_editor::viewport::ViewportRenderer;
use acacia_rendering_editor::viewport::test_support::authoring_overlay::lit_renderer;
use acacia_rendering_editor::viewport::test_support::authoring_overlay::painted;
use glam::Vec3;

#[test]
fn selecting_a_guided_node_paints_the_overlay_again() {
    crate::initialize_editor_registry();
    let (mut r, _) = lit_renderer();
    let first = painted(&mut r);

    r.set_selection(Some("light".to_string()));
    let selected = painted(&mut r);

    assert_ne!(selected.revision, first.revision);
}

#[test]
fn moving_a_guided_light_paints_the_overlay_again() {
    crate::initialize_editor_registry();
    let (mut r, light) = lit_renderer();
    let first = painted(&mut r);

    r.app
        .world
        .add_component(light, at(Vec3::new(0.25, 0.0, 0.0)));
    let moved = painted(&mut r);

    assert_ne!(moved.revision, first.revision);
}

#[test]
fn an_overlay_drawing_the_same_marks_is_not_painted_again() {
    crate::initialize_editor_registry();
    let (mut r, _) = lit_renderer();

    let first = painted(&mut r);
    let second = painted(&mut r);

    assert_eq!(second.revision, first.revision);
    assert!(
        std::sync::Arc::ptr_eq(&second.pixels, &first.pixels),
        "an unchanged overlay should share the pixels painted for it"
    );
}

#[test]
fn moving_the_editor_camera_paints_the_overlay_again() {
    crate::initialize_editor_registry();
    let (mut r, _) = lit_renderer();
    let first = painted(&mut r);

    r.orbit_view(40.0, 10.0);
    let moved = painted(&mut r);

    assert_ne!(moved.revision, first.revision);
}

#[test]
fn resizing_paints_the_overlay_again_at_the_new_size() {
    crate::initialize_editor_registry();
    let (mut r, _) = lit_renderer();
    let first = painted(&mut r);

    r.resize(80, 48);
    let resized = painted(&mut r);

    assert_ne!(resized.revision, first.revision);
    assert_eq!(resized.pixels.len(), 80 * 48 * 4);
}

#[test]
fn an_overlay_that_draws_nothing_is_not_painted() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(64, 64);

    assert!(
        r.authoring_overlay().is_none(),
        "a viewport with nothing to guide should paint no overlay"
    );
}

#[test]
fn an_overlay_drawn_again_after_drawing_nothing_has_a_new_revision() {
    crate::initialize_editor_registry();
    let (mut r, light) = lit_renderer();
    let first = painted(&mut r);

    assert!(r.app.world.remove_component::<PointLight3D>(light));
    assert!(r.authoring_overlay().is_none());
    r.app.world.add_component(light, PointLight3D::default());
    let again = painted(&mut r);

    assert_ne!(
        again.revision, first.revision,
        "a frontend still showing the first overlay must not take the new one for it"
    );
}

#[test]
fn gizmo_drawer_lines_paint_the_overlay() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(64, 64);
    let green = [0, 255, 0, 255];
    r.set_extension_gizmos(
        vec![GizmoLine {
            from: [-1.0, 0.0, 0.0],
            to: [1.0, 0.0, 0.0],
            rgba: green,
        }],
        Vec::new(),
    );

    let overlay = r
        .authoring_overlay()
        .expect("a gizmo drawer's line should paint an authoring overlay");
    let drawn = overlay
        .pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| **pixel == green)
        .count();

    assert!(
        drawn >= 16,
        "the line should cross the view, painted {drawn} pixels"
    );
}

/// A gizmo point is a square of fixed screen size, wherever the camera is.
#[test]
fn gizmo_drawer_points_paint_a_fixed_size_square() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(64, 64);
    let blue = [0, 0, 255, 255];
    let point = |position| GizmoPoint {
        position,
        rgba: blue,
    };
    let blue_pixels = |r: &mut ViewportRenderer| {
        r.authoring_overlay()
            .expect("a gizmo drawer's point should paint an authoring overlay")
            .pixels
            .as_chunks::<4>()
            .0
            .iter()
            .filter(|pixel| **pixel == blue)
            .count()
    };

    let target = r.camera().target();
    r.set_extension_gizmos(Vec::new(), vec![point(target.to_array())]);
    assert_eq!(blue_pixels(&mut r), 49, "a 7 by 7 pixel square");

    let nearer = target.lerp(r.camera().eye(), 0.5);
    r.set_extension_gizmos(Vec::new(), vec![point(nearer.to_array())]);
    assert_eq!(blue_pixels(&mut r), 49, "the same square nearer the camera");
}

#[test]
fn the_active_tools_lines_paint_the_overlay() {
    crate::initialize_editor_registry();
    let mut r = ViewportRenderer::new(64, 64);
    let red = [255, 0, 0, 255];

    r.set_tool_shapes(vec![ToolShape::Line {
        from: [-1.0, 0.0, 0.0],
        to: [1.0, 0.0, 0.0],
        color: [1.0, 0.0, 0.0, 1.0],
        overlay: true,
    }]);
    let drawn = r
        .authoring_overlay()
        .expect("a tool line should draw an authoring overlay");
    assert!(
        drawn.pixels.as_chunks::<4>().0.contains(&red),
        "the tool's line should be painted in its colour"
    );

    r.set_tool_shapes(Vec::new());
    assert!(
        r.authoring_overlay().is_none(),
        "a tool that draws nothing should leave no overlay"
    );
}
