// -----------------------------------------------------------------------
// Retina pointer coordinate mapping.
//
// Window input arrives in physical pixels (winit reports `CursorMoved` as a
// `PhysicalPosition`, which the input backend stores verbatim in
// `Mouse/Position`), while every public UI pointer surface -- the
// `UIPointerFacts` a published action carries, `hit_test_canvas_at`, and the
// `hit_test_canvas_from_window` entry point behind the scripting FFI's
// `HitTestWindow` -- is logical. On a 2x window a physical `[20, 20]` pointer
// must therefore reach the hit test as logical `[10, 10]`.
// -----------------------------------------------------------------------

/// Two 16px squares that do not overlap: `#near` covers logical `[10, 10]` and
/// `#far` covers logical `[20, 20]`, so a pointer landing on the wrong one is
/// exactly the "forgot to divide by the scale factor" failure.
const RETINA_POINTER_DOC: &str = r#"<!DOCTYPE html><html><head><style>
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
    drive_window_pointer(&mut world, [20.0, 20.0], &["LeftButton"]);
    step_ui_input(&mut world);
    drive_window_pointer(&mut world, [20.0, 20.0], &[]);
    step_ui_input(&mut world);

    assert_eq!(
        canvas(&world, entity).hovered_node,
        Some(near),
        "a physical [20, 20] pointer on a 2x window hovers the element covering logical [10, 10]"
    );

    let stream = world.resource::<acacia_events::EngineEventQueue>();
    for kind in [
        (UIEventId::Hover, UIEventPhase::Start),
        (UIEventId::Press, UIEventPhase::Start),
        (UIEventId::Press, UIEventPhase::End),
        (UIEventId::Click, UIEventPhase::End),
    ] {
        let actions = stream.ui_actions();
        let record = actions
            .iter()
            .rfind(|record| record.event.what() == kind)
            .unwrap_or_else(|| panic!("{kind:?} should be published"));
        assert_eq!(
            record.node, near,
            "{kind:?} must target the element under logical [10, 10]"
        );
        assert_eq!(
            pointer_window_position(record),
            [10.0, 10.0],
            "{kind:?} must carry logical window coordinates, not the physical [20, 20]"
        );
    }
    drop(stream);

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

    drive_window_pointer(&mut world, [20.0, 20.0], &["LeftButton"]);
    step_ui_input(&mut world);

    assert_eq!(
        canvas(&world, entity).hovered_node,
        Some(far),
        "without a display scale the physical pointer is already logical"
    );
    let stream = world.resource::<acacia_events::EngineEventQueue>();
    let actions = stream.ui_actions();
    let down = actions
        .iter()
        .find(|record| record.event.what() == (UIEventId::Press, UIEventPhase::Start))
        .expect("the pointer press should be published");
    assert_eq!(down.node, far);
    assert_eq!(pointer_window_position(down), [20.0, 20.0]);
}

/// The logical window position one published pointer action reports.
fn pointer_window_position(record: &acacia_ui_mount::action_events::UIActionRecord) -> [f32; 2] {
    match record.event.payload.data() {
        Ok(UIActionPayloadData::Pointer(facts)) => [facts.window_x, facts.window_y],
        other => panic!("a pointer action must carry pointer facts, got {other:?}"),
    }
}
