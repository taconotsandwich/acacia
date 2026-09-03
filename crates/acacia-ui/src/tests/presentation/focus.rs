// -----------------------------------------------------------------------
// Focus: who may hold it, where it goes next, and what that publishes.
// -----------------------------------------------------------------------

/// A document with a known focus order: two text inputs around a slider, a
/// disabled input, and a button, which holds no keyboard focus today.
fn focus_state() -> MountedUiInstance {
    mounted(
        r#"<html><body><input id="first" type="text"></input><slider id="dial" min="0" max="10" value="4"></slider><input id="second" type="text"></input><input id="off" type="text" disabled="true"></input><button id="press">Press</button></body></html>"#,
    )
}

/// The canvas these tests publish actions for. Focus publishes a blur/focus
/// pair addressed to a canvas; which entity it is never matters here.
fn focus_canvas() -> acacia_core::Entity {
    acacia_core::Entity::new(7, 1)
}

/// The kinds one stream published, in order.
fn published(stream: &UiActionStream) -> Vec<UiActionKind> {
    stream.iter().map(|record| record.event.kind).collect()
}

#[test]
fn focus_lands_on_the_control_and_publishes_one_blur_and_one_focus() {
    let mut state = focus_state();
    let mut stream = UiActionStream::new();
    let first = node(&state, "first");
    let second = node(&state, "second");
    let first_handle = handle(&state, "first");
    let second_handle = handle(&state, "second");

    assert_eq!(
        try_presentation_focus(&mut state, Some(&mut stream), focus_canvas(), first_handle),
        Ok(true)
    );
    assert_eq!(state.focused_node, Some(first));
    assert_eq!(published(&stream), vec![UiActionKind::Focus]);

    // Asking for the focus an element already holds changes nothing, so
    // nothing more is published.
    assert_eq!(
        try_presentation_focus(&mut state, Some(&mut stream), focus_canvas(), first_handle),
        Ok(false)
    );
    assert_eq!(published(&stream), vec![UiActionKind::Focus]);

    assert_eq!(
        try_presentation_focus(&mut state, Some(&mut stream), focus_canvas(), second_handle),
        Ok(true)
    );
    assert_eq!(state.focused_node, Some(second));
    assert_eq!(
        published(&stream),
        vec![UiActionKind::Focus, UiActionKind::Blur, UiActionKind::Focus],
        "moving focus blurs where it was before it focuses where it went"
    );
}

#[test]
fn an_element_that_holds_no_keyboard_focus_is_refused_and_focus_stays_put() {
    let mut state = focus_state();
    let first = node(&state, "first");
    let first_handle = handle(&state, "first");
    assert_eq!(
        try_presentation_focus(&mut state, None, focus_canvas(), first_handle),
        Ok(true)
    );

    for authored_id in ["press", "off"] {
        let refused = handle(&state, authored_id);
        assert_eq!(
            try_presentation_focus(&mut state, None, focus_canvas(), refused),
            Err(UiCommandError::PropertyNotWritable),
            "`{authored_id}` holds no keyboard focus"
        );
        assert_eq!(
            state.focused_node,
            Some(first),
            "a refused focus leaves focus where it was"
        );
    }
}

#[test]
fn a_stale_handle_is_refused_before_focus_moves() {
    let state = focus_state();
    let stale = handle(&state, "first");
    let mut remounted = focus_state();
    remounted.adopt_identity_of(&state);

    assert_eq!(
        try_presentation_focus(&mut remounted, None, focus_canvas(), stale),
        Err(UiCommandError::StaleGeneration)
    );
    assert_eq!(remounted.focused_node, None);
}

#[test]
fn clearing_focus_publishes_one_blur_and_is_idempotent() {
    let mut state = focus_state();
    let mut stream = UiActionStream::new();
    let dial = handle(&state, "dial");
    assert_eq!(
        try_presentation_focus(&mut state, None, focus_canvas(), dial),
        Ok(true)
    );

    assert!(clear_presentation_focus(
        &mut state,
        Some(&mut stream),
        focus_canvas()
    ));
    assert_eq!(state.focused_node, None);
    assert_eq!(published(&stream), vec![UiActionKind::Blur]);

    assert!(
        !clear_presentation_focus(&mut state, Some(&mut stream), focus_canvas()),
        "a document with no focus is already clear"
    );
    assert_eq!(published(&stream), vec![UiActionKind::Blur]);
}

#[test]
fn sequential_movement_walks_authored_order_and_wraps() {
    let mut state = focus_state();
    let canvas = focus_canvas();
    let order = ["first", "dial", "second"].map(|id| node(&state, id));

    // Focus that is nowhere enters at the end the direction comes from.
    assert_eq!(
        move_presentation_focus(&mut state, None, canvas, UiFocusDirection::Next),
        Some(state.identify(order[0]))
    );
    for expected in [order[1], order[2], order[0]] {
        assert_eq!(
            move_presentation_focus(&mut state, None, canvas, UiFocusDirection::Next),
            Some(state.identify(expected))
        );
        assert_eq!(state.focused_node, Some(expected));
    }

    for expected in [order[2], order[1], order[0]] {
        assert_eq!(
            move_presentation_focus(&mut state, None, canvas, UiFocusDirection::Previous),
            Some(state.identify(expected))
        );
    }

    clear_presentation_focus(&mut state, None, canvas);
    assert_eq!(
        move_presentation_focus(&mut state, None, canvas, UiFocusDirection::Previous),
        Some(state.identify(order[2])),
        "moving backwards from nowhere enters at the end"
    );
}

#[test]
fn spatial_movement_reports_no_move_and_leaves_focus_alone() {
    let mut state = focus_state();
    let canvas = focus_canvas();
    let mut stream = UiActionStream::new();
    let dial_handle = handle(&state, "dial");
    assert_eq!(
        try_presentation_focus(&mut state, None, canvas, dial_handle),
        Ok(true)
    );
    let dial = node(&state, "dial");

    for direction in [
        UiFocusDirection::Left,
        UiFocusDirection::Right,
        UiFocusDirection::Up,
        UiFocusDirection::Down,
    ] {
        assert_eq!(
            move_presentation_focus(&mut state, Some(&mut stream), canvas, direction),
            None,
            "{direction:?} has no order to walk yet"
        );
        assert_eq!(state.focused_node, Some(dial));
    }
    assert!(
        published(&stream).is_empty(),
        "a move that did not happen publishes nothing"
    );
}

#[test]
fn a_document_with_one_focusable_element_reports_no_move_from_it() {
    let mut state = mounted(
        r#"<html><body><input id="only" type="text"></input><button id="press">Press</button></body></html>"#,
    );
    let canvas = focus_canvas();
    let only = handle(&state, "only");
    assert_eq!(
        move_presentation_focus(&mut state, None, canvas, UiFocusDirection::Next),
        Some(only)
    );
    assert_eq!(
        move_presentation_focus(&mut state, None, canvas, UiFocusDirection::Next),
        None,
        "wrapping onto the element that already holds focus is not a move"
    );
}
