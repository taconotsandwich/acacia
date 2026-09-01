// -----------------------------------------------------------------------
// Retina pointer coordinate mapping.
//
// Window input arrives in physical pixels (winit reports `CursorMoved` as a
// `PhysicalPosition`, which the input backend stores verbatim in
// `Mouse/Position`), while every public UI pointer surface -- routed
// `UiEvent` positions, `hit_test_canvas_at`, and the `hit_test_canvas_from_window`
// entry point behind the scripting FFI's `HitTestWindow` -- is logical. On a 2x
// window a physical `[20, 20]` pointer must therefore reach the hit test as
// logical `[10, 10]`.
// -----------------------------------------------------------------------

/// Two 16px squares that do not overlap: `#near` covers logical `[10, 10]` and
/// `#far` covers logical `[20, 20]`, so a pointer landing on the wrong one is
/// exactly the "forgot to divide by the scale factor" failure.
const RETINA_POINTER_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#near { position: absolute; left: 0; top: 0; width: 16px; height: 16px; }
#far { position: absolute; left: 16px; top: 16px; width: 16px; height: 16px; }
</style></head><body><div id="near"></div><div id="far"></div></body></html>"#;

#[test]
fn retina_window_pointer_routes_physical_input_as_logical_canvas_coordinates() {
    // 400x400 physical pixels at 2x is a 200x200 logical canvas.
    let (mut world, entity) = input_canvas_scaled(RETINA_POINTER_DOC, 400, 400, 2.0);
    let near = node_index(&world, entity, "#near");
    let far = node_index(&world, entity, "#far");

    // Press and release a physical [20, 20] pointer.
    world
        .resource_mut::<acacia_input::InputResource>()
        .drive_pointer([20.0, 20.0], &["Left"]);
    ui_input_system(&mut world);
    world
        .resource_mut::<acacia_input::InputResource>()
        .drive_pointer([20.0, 20.0], &[] as &[&str]);
    ui_input_system(&mut world);

    assert_eq!(
        canvas(&world, entity).hovered_node,
        Some(near),
        "a physical [20, 20] pointer on a 2x window hovers the element covering logical [10, 10]"
    );

    let queue = world.resource::<UiEventQueue>();
    for event_type in [
        UiEventType::PointerEnter,
        UiEventType::PointerDown,
        UiEventType::PointerUp,
        UiEventType::Click,
    ] {
        let event = queue
            .events
            .iter()
            .find(|event| event.event_type == event_type)
            .unwrap_or_else(|| panic!("{event_type:?} should reach the event queue"));
        assert_eq!(
            event.dom_index, near,
            "{event_type:?} must target the element under logical [10, 10]"
        );
        assert_eq!(
            event.position,
            [10.0, 10.0],
            "{event_type:?} must carry logical canvas coordinates, not the physical [20, 20]"
        );
    }
    drop(queue);

    // The public window hit-test takes logical pixels: [10, 10] resolves the
    // element the pointer is really over, and handing it the unconverted
    // physical position resolves a different element entirely.
    let state = canvas(&world, entity);
    assert_eq!(
        hit_test_canvas_from_window(&world, &state, [10.0, 10.0]),
        Some(near),
        "the public window hit-test consumes logical window coordinates"
    );
    assert_eq!(
        hit_test_canvas_from_window(&world, &state, [20.0, 20.0]),
        Some(far),
        "logical [20, 20] is a different element, so the routed pointer really was converted"
    );
    assert_eq!(
        canvas_position_from_window(&world, &state, [10.0, 10.0]),
        Some([10.0, 10.0]),
        "a constant-pixel overlay maps logical window pixels one-to-one onto canvas pixels"
    );
}

#[test]
fn unscaled_window_pointer_keeps_physical_and_logical_coordinates_aligned() {
    // The same physical pointer on a 1x window stays at [20, 20] and therefore
    // hits the other element -- the difference above is the scale factor.
    let (mut world, entity) = input_canvas_scaled(RETINA_POINTER_DOC, 200, 200, 1.0);
    let far = node_index(&world, entity, "#far");

    world
        .resource_mut::<acacia_input::InputResource>()
        .drive_pointer([20.0, 20.0], &["Left"]);
    ui_input_system(&mut world);

    assert_eq!(
        canvas(&world, entity).hovered_node,
        Some(far),
        "without a display scale the physical pointer is already logical"
    );
    let queue = world.resource::<UiEventQueue>();
    let down = queue
        .events
        .iter()
        .find(|event| event.event_type == UiEventType::PointerDown)
        .expect("pointer press should reach the event queue");
    assert_eq!(down.dom_index, far);
    assert_eq!(down.position, [20.0, 20.0]);
}
