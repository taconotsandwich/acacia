use acacia_ecs::WorldTransform2D;
use acacia_editor_test_support::ui_fixtures::PREVIEW_PICK_FIXTURE;
use acacia_editor_test_support::ui_fixtures::approx4;
use acacia_editor_test_support::ui_fixtures::drive_preview_ui_systems;
use acacia_editor_test_support::ui_fixtures::loaded_ui_document;
use acacia_editor_test_support::ui_fixtures::preview_canvas_state;
use acacia_editor_test_support::ui_fixtures::preview_element_rect;
use acacia_editor_test_support::ui_fixtures::preview_normalized_center;
use acacia_editor_test_support::ui_fixtures::screen_camera_canvas;
use acacia_rendering_editor::viewport::ViewportRenderer;

#[cfg(feature = "acacia-rendering2d")]
#[test]
fn preview_click_selects_authored_element_in_screen_camera_mode() {
    crate::initialize_editor_registry();
    let mut renderer = ViewportRenderer::new(320, 240);
    let camera = renderer.app.world.spawn();
    renderer
        .app
        .world
        .add_component(camera, acacia_render2d::Camera2D::default());
    renderer.app.world.add_component(camera, WorldTransform2D::identity());

    let entity = renderer.app.world.spawn();
    renderer.app.world.add_component(
        entity,
        screen_camera_canvas(loaded_ui_document(PREVIEW_PICK_FIXTURE), camera),
    );
    drive_preview_ui_systems(&mut renderer.app.world);

    let (alpha, beta) = {
        let state = preview_canvas_state(&renderer.app.world, entity);
        (
            preview_normalized_center(&renderer.app.world, &state, "alpha"),
            preview_normalized_center(&renderer.app.world, &state, "beta"),
        )
    };

    assert_eq!(
        renderer.ui_document_element_at_normalized(alpha).as_deref(),
        Some("alpha")
    );
    assert_eq!(
        renderer.ui_document_element_at_normalized(beta).as_deref(),
        Some("beta")
    );
}

#[cfg(feature = "acacia-rendering2d")]
#[test]
fn preview_selection_highlight_matches_layout_rect_in_screen_camera_mode() {
    crate::initialize_editor_registry();
    let mut renderer = ViewportRenderer::new(320, 240);
    let camera = renderer.app.world.spawn();
    renderer
        .app
        .world
        .add_component(camera, acacia_render2d::Camera2D::default());
    renderer.app.world.add_component(camera, WorldTransform2D::identity());

    let entity = renderer.app.world.spawn();
    renderer.app.world.add_component(
        entity,
        screen_camera_canvas(loaded_ui_document(PREVIEW_PICK_FIXTURE), camera),
    );
    drive_preview_ui_systems(&mut renderer.app.world);

    let expected = preview_element_rect(
        &renderer.app.world,
        &preview_canvas_state(&renderer.app.world, entity),
        "alpha",
    );
    renderer.set_ui_selection_highlight(Some("alpha".to_string()));
    let got = renderer
        .ui_document_selection_highlight_rect()
        .expect("selected element resolves to a rect");
    assert!(
        approx4(got, expected),
        "highlight rect {got:?} should match layout rect {expected:?}"
    );
}
