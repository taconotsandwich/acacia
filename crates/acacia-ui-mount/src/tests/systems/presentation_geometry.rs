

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
        crate::presentation_element_rect(&world, &state, acacia_ui_api::UIElementId::NONE),
        Err(acacia_ui_api::UICommandError::UnknownElement),
        "a box is answered for an element of this mount or not at all"
    );
}

#[test]
fn a_hidden_element_has_an_empty_box_and_leaves_the_focus_order() {
    let (mut world, entity) = input_canvas_scaled(
        r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
input { width: 20px; height: 20px; }
</style></head><body><input id="first" type="text"></input><input id="second" type="text"></input></body></html>"#,
        200,
        200,
        1.0,
    );
    assert!(element_rect(&world, entity, "first").is_ok());

    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        let first = state.element_handle(world, "first").expect("authored id");
        assert_eq!(crate::set_presentation_hidden(world, state, first, true), Ok(true));
    });
    ui_style_resolution_system(&mut world);
    ui_layout_system(&mut world);

    let hidden = element_rect(&world, entity, "first").expect("a hidden element still answers");
    assert_eq!(
        [hidden.x, hidden.y, hidden.width.get(), hidden.height.get()],
        [0.0, 0.0, 0.0, 0.0],
        "an element the runtime gate hid draws nothing, so its box is empty"
    );

    crate::test_support::systems::with_canvas_mut(&mut world, entity, |world, state| {
        let first = state.element_handle(world, "first").expect("authored id");
        let second = state.element_handle(world, "second").expect("authored id");
        assert_eq!(
            crate::try_presentation_focus(world, state, None, entity, first),
            Err(acacia_ui_api::UICommandError::PropertyNotWritable),
            "a hidden element cannot be focused"
        );
        assert_eq!(
            crate::move_presentation_focus(
                world,
                state,
                None,
                entity,
                acacia_ui_api::UIFocusDirection::Next
            ),
            Some(second),
            "sequential movement skips what nothing draws"
        );
    });
}

#[test]
fn a_hit_test_names_the_element_and_measures_from_its_own_box() {
    let (world, entity) = input_canvas_scaled(GEOMETRY_DOC, 400, 400, 2.0);
    let far = node_index(&world, entity, "#far");
    let state = canvas(&world, entity);
    let store = world.resource::<UIDocumentStore>();
    let hit_test = |point| {
        crate::presentation_hit_test_window(&world, &store, PRIMARY_WINDOW_ID, point)
            .expect("the window holds a canvas")
    };

    let hit = hit_test([20.0, 20.0]);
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
    let miss = hit_test([220.0, 220.0]);
    assert_eq!(miss.element.get(), None);
    assert_eq!([miss.window_x, miss.window_y], [220.0, 220.0]);
    assert_eq!(
        [miss.local_x, miss.local_y],
        [0.0, 0.0],
        "nothing hit means no box to measure from"
    );

    let nowhere = hit_test([f32::NAN, 0.0]);
    assert_eq!(
        nowhere.element.get(),
        None,
        "a point that is not a number hits nothing rather than being tested"
    );
    assert_eq!(
        crate::presentation_hit_test_window(&world, &store, acacia_window::WindowId(9), [20.0, 20.0]),
        None,
        "a window holding no canvas is not asked"
    );
}
