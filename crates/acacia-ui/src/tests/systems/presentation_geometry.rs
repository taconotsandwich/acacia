// -----------------------------------------------------------------------
// Presentation geometry: where an element is on its window, and what is
// under a point.
//
// Both answers are in logical window coordinates. A canvas is laid out in
// its own pixels and drawn somewhere on a window at some scale; the pointer
// path already maps a window position onto the canvas, and these read that
// mapping the other way. On a 2x window the display scale is the difference
// between a logical answer and a physical one, so these documents are the
// same ones the pointer tests use.
// -----------------------------------------------------------------------

/// Two 16px squares that do not overlap, laid out at known canvas positions:
/// `#near` covers `[0, 0]` to `[16, 16]` and `#far` covers `[16, 16]` to
/// `[32, 32]`.
const GEOMETRY_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#near { position: absolute; left: 0; top: 0; width: 16px; height: 16px; }
#far { position: absolute; left: 16px; top: 16px; width: 16px; height: 16px; }
</style></head><body><div id="near"></div><div id="far"></div></body></html>"#;

/// The rectangle one authored id occupies on its window.
fn element_rect(
    world: &World,
    entity: acacia_core::Entity,
    authored_id: &str,
) -> Result<acacia_ui_api::UiElementRect, acacia_ui_api::UiCommandError> {
    let state = canvas(world, entity);
    let element = state
        .element_handle(authored_id)
        .expect("test document authors this id");
    crate::presentation_element_rect(world, &state, element)
}

#[test]
fn an_element_rect_is_logical_window_coordinates_whatever_the_display_scale() {
    // The same 32x32 logical canvas twice: once on a 1x window, once on a 2x
    // one. A rect that carried physical pixels would double with the scale.
    for (width, height, scale) in [(200u32, 200u32, 1.0f64), (400, 400, 2.0)] {
        let (world, entity) = input_canvas_scaled(GEOMETRY_DOC, width, height, scale);
        let rect = element_rect(&world, entity, "far").expect("`far` is laid out");
        assert_eq!(rect.window, PRIMARY_WINDOW_ID.0);
        assert_eq!(
            [rect.x, rect.y, rect.width.get(), rect.height.get()],
            [16.0, 16.0, 16.0, 16.0],
            "an element rect is logical, so a {scale}x display does not scale it"
        );
    }
}

#[test]
fn an_identity_this_mount_never_handed_out_is_refused_rather_than_placed() {
    let (world, entity) = input_canvas_scaled(GEOMETRY_DOC, 200, 200, 1.0);
    let state = canvas(&world, entity);
    assert_eq!(
        crate::presentation_element_rect(&world, &state, acacia_ui_api::UiElementId::NONE),
        Err(acacia_ui_api::UiCommandError::UnknownElement),
        "a box is answered for an element of this mount or not at all"
    );
}

#[test]
fn a_hidden_element_has_an_empty_box_and_leaves_the_focus_order() {
    let (mut world, entity) = input_canvas_scaled(
        r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
input { width: 20px; height: 20px; }
</style></head><body><input id="first" type="text"></input><input id="second" type="text"></input></body></html>"#,
        200,
        200,
        1.0,
    );
    assert!(element_rect(&world, entity, "first").is_ok());

    {
        let store = world.resource_mut::<UiDocumentStore>();
        let state = store.get_mut(entity).expect("the canvas is mounted");
        let first = state.element_handle("first").expect("authored id");
        assert_eq!(crate::set_presentation_visible(state, first, false), Ok(true));
    }
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);

    let hidden = element_rect(&world, entity, "first").expect("a hidden element still answers");
    assert_eq!(
        [hidden.x, hidden.y, hidden.width.get(), hidden.height.get()],
        [0.0, 0.0, 0.0, 0.0],
        "an element the runtime gate hid draws nothing, so its box is empty"
    );

    let store = world.resource_mut::<UiDocumentStore>();
    let state = store.get_mut(entity).expect("the canvas is mounted");
    let first = state.element_handle("first").expect("authored id");
    let second = state.element_handle("second").expect("authored id");
    assert_eq!(
        crate::try_presentation_focus(state, None, entity, first),
        Err(acacia_ui_api::UiCommandError::PropertyNotWritable),
        "a hidden element cannot be focused"
    );
    assert_eq!(
        crate::move_presentation_focus(
            state,
            None,
            entity,
            acacia_ui_api::UiFocusDirection::Next
        ),
        Some(second),
        "sequential movement skips what nothing draws"
    );
}

#[test]
fn a_hit_test_names_the_element_and_measures_from_its_own_box() {
    let (world, entity) = input_canvas_scaled(GEOMETRY_DOC, 400, 400, 2.0);
    let far = node_index(&world, entity, "#far");
    let state = canvas(&world, entity);

    let hit = crate::presentation_hit_test(&world, &state, [20.0, 20.0]);
    assert_eq!(hit.window, PRIMARY_WINDOW_ID.0);
    assert_eq!(hit.element.get(), Some(state.identify(far)));
    assert_eq!([hit.window_x, hit.window_y], [20.0, 20.0]);
    assert_eq!(
        [hit.local_x, hit.local_y],
        [4.0, 4.0],
        "local coordinates are measured from the hit element's own box"
    );

    // Past the edge of a 200x200 logical canvas, so not even the body is under
    // it: a point inside the document would hit whatever fills it.
    let miss = crate::presentation_hit_test(&world, &state, [220.0, 220.0]);
    assert_eq!(miss.element.get(), None);
    assert_eq!([miss.window_x, miss.window_y], [220.0, 220.0]);
    assert_eq!(
        [miss.local_x, miss.local_y],
        [0.0, 0.0],
        "nothing hit means no box to measure from"
    );

    let nowhere = crate::presentation_hit_test(&world, &state, [f32::NAN, 0.0]);
    assert_eq!(
        nowhere.element.get(),
        None,
        "a point that is not a number hits nothing rather than being tested"
    );
}
