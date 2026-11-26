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
