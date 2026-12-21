use crate::action_events::UIActionQueueExt;
// -----------------------------------------------------------------------
// Focus: who may hold it, where it goes next, and what that publishes.
// -----------------------------------------------------------------------

const FOCUS_HTML: &str = concat!(
    r#"<!DOCTYPE html><html><body>"#,
    r#"<input id="first" type="text">"#,
    r#"<input id="dial" type="range" min="0" max="10" value="4">"#,
    r#"<input id="second" type="text">"#,
    r#"<button id="press">Press</button>"#,
    r#"<input id="off" type="text" disabled="true">"#,
    r#"</body></html>"#,
);

/// A document with a known focus order: two text inputs around a slider, a
/// button, and a disabled input, which holds no keyboard focus at all.
fn focus_state() -> (World, MountedUIInstance) {
    mounted(FOCUS_HTML)
}

/// The canvas these tests publish actions for. Focus publishes a blur/focus
/// pair addressed to a canvas; which entity it is never matters here.
fn focus_canvas() -> acacia_core::Entity {
    acacia_core::Entity::new(7, 1)
}

/// The kinds one stream published, in order.
fn published(queue: &acacia_events::EngineEventQueue) -> Vec<(UIEventId, UIEventPhase)> {
    queue.ui_actions().iter().map(|record| record.event.what()).collect()
}

#[test]
fn focus_lands_on_the_control_and_publishes_one_blur_and_one_focus() {
    let (mut world, mut state) = focus_state();
    let mut queue = acacia_events::EngineEventQueue::new();
    let first = node(&world, &state, "first");
    let second = node(&world, &state, "second");
    let first_handle = handle(&world, &state, "first");
    let second_handle = handle(&world, &state, "second");

    assert_eq!(
        try_presentation_focus(
            &mut world,
            &mut state,
            Some(&mut crate::action_events::UIActionSink::new(&mut queue)),
            focus_canvas(),
            first_handle,
        ),
        Ok(true)
    );
    assert_eq!(state.focused_node, Some(first));
    assert_eq!(
        published(&queue),
        vec![
            (UIEventId::Focus, UIEventPhase::Start),
            (UIEventId::FocusIn, UIEventPhase::End),
        ]
    );

    // Asking for the focus an element already holds changes nothing, so
    // nothing more is published.
    assert_eq!(
        try_presentation_focus(
            &mut world,
            &mut state,
            Some(&mut crate::action_events::UIActionSink::new(&mut queue)),
            focus_canvas(),
            first_handle,
        ),
        Ok(false)
    );
    assert_eq!(
        published(&queue),
        vec![
            (UIEventId::Focus, UIEventPhase::Start),
            (UIEventId::FocusIn, UIEventPhase::End),
        ]
    );

    assert_eq!(
        try_presentation_focus(
            &mut world,
            &mut state,
            Some(&mut crate::action_events::UIActionSink::new(&mut queue)),
            focus_canvas(),
            second_handle,
        ),
        Ok(true)
    );
    assert_eq!(state.focused_node, Some(second));
    assert_eq!(
        published(&queue),
        vec![
            (UIEventId::Focus, UIEventPhase::Start),
            (UIEventId::FocusIn, UIEventPhase::End),
            (UIEventId::Focus, UIEventPhase::End),
            (UIEventId::FocusOut, UIEventPhase::End),
            (UIEventId::Focus, UIEventPhase::Start),
            (UIEventId::FocusIn, UIEventPhase::End),
        ],
        "moving focus emits blur and focusout where it was before focus and focusin where it went"
    );
}

#[test]
fn an_element_that_holds_no_keyboard_focus_is_refused_and_focus_stays_put() {
    let (mut world, mut state) = focus_state();
    let first = node(&world, &state, "first");
    let first_handle = handle(&world, &state, "first");
    assert_eq!(
        try_presentation_focus(&mut world, &mut state, None, focus_canvas(), first_handle),
        Ok(true)
    );

    let refused = handle(&world, &state, "off");
    assert_eq!(
        try_presentation_focus(&mut world, &mut state, None, focus_canvas(), refused),
        Err(UICommandError::PropertyNotWritable),
        "a disabled control holds no keyboard focus"
    );
    assert_eq!(
        state.focused_node,
        Some(first),
        "a refused focus leaves focus where it was"
    );
}

#[test]
fn a_stale_handle_is_refused_before_focus_moves() {
    let mut world = World::new();
    let canvas = world.spawn();
    let state = mounted_on(&mut world, canvas, FOCUS_HTML);
    let stale = handle(&world, &state, "first");
    state.unmount(&mut world);
    let mut remounted = mounted_on(&mut world, canvas, FOCUS_HTML);
    remounted.adopt_identity_of(&state);

    assert_eq!(
        try_presentation_focus(&mut world, &mut remounted, None, focus_canvas(), stale),
        Err(UICommandError::StaleGeneration)
    );
    assert_eq!(remounted.focused_node, None);
}

#[test]
fn clearing_focus_publishes_one_blur_and_is_idempotent() {
    let (mut world, mut state) = focus_state();
    let mut queue = acacia_events::EngineEventQueue::new();
    let dial = handle(&world, &state, "dial");
    assert_eq!(
        try_presentation_focus(&mut world, &mut state, None, focus_canvas(), dial),
        Ok(true)
    );

    assert!(clear_presentation_focus(
        &mut world,
        &mut state,
        Some(&mut crate::action_events::UIActionSink::new(&mut queue)),
        focus_canvas()
    ));
    assert_eq!(state.focused_node, None);
    assert_eq!(
        published(&queue),
        vec![
            (UIEventId::Focus, UIEventPhase::End),
            (UIEventId::FocusOut, UIEventPhase::End),
        ]
    );

    assert!(
        !clear_presentation_focus(
            &mut world,
            &mut state,
            Some(&mut crate::action_events::UIActionSink::new(&mut queue)),
            focus_canvas(),
        ),
        "a document with no focus is already clear"
    );
    assert_eq!(
        published(&queue),
        vec![
            (UIEventId::Focus, UIEventPhase::End),
            (UIEventId::FocusOut, UIEventPhase::End),
        ]
    );
}

#[test]
fn sequential_movement_walks_authored_order_and_wraps() {
    let (mut world, mut state) = focus_state();
    let canvas = focus_canvas();
    let order = ["first", "dial", "second", "press"].map(|id| node(&world, &state, id));

    // Focus that is nowhere enters at the end the direction comes from.
    assert_eq!(
        move_presentation_focus(&mut world, &mut state, None, canvas, UIFocusDirection::Next),
        Some(state.identify(order[0]))
    );
    for expected in [order[1], order[2], order[3], order[0]] {
        assert_eq!(
            move_presentation_focus(&mut world, &mut state, None, canvas, UIFocusDirection::Next),
            Some(state.identify(expected))
        );
        assert_eq!(state.focused_node, Some(expected));
    }

    for expected in [order[3], order[2], order[1], order[0]] {
        assert_eq!(
            move_presentation_focus(&mut world, &mut state, None, canvas, UIFocusDirection::Previous),
            Some(state.identify(expected))
        );
    }

    clear_presentation_focus(&mut world, &mut state, None, canvas);
    assert_eq!(
        move_presentation_focus(&mut world, &mut state, None, canvas, UIFocusDirection::Previous),
        Some(state.identify(order[3])),
        "moving backwards from nowhere enters at the end"
    );
}

#[test]
fn sequential_movement_takes_the_place_an_element_named() {
    let (mut world, mut state) = mounted(concat!(
        r#"<!DOCTYPE html><html><body>"#,
        r#"<input id="first" type="text"></input>"#,
        r#"<input id="skipped" type="text" tabindex="-1"></input>"#,
        r#"<button id="last" tabindex="1">Press</button>"#,
        r#"</body></html>"#,
    ));
    let canvas = focus_canvas();
    let first = node(&world, &state, "first");
    let skipped = node(&world, &state, "skipped");
    let last = node(&world, &state, "last");
    let out_of_the_walk = handle(&world, &state, "skipped");

    let walked: Vec<Option<Entity>> = (0..3)
        .map(|_| {
            move_presentation_focus(&mut world, &mut state, None, canvas, UIFocusDirection::Next);
            state.focused_node
        })
        .collect();
    assert_eq!(
        walked,
        vec![Some(last), Some(first), Some(last)],
        "the element naming a place should come first however late it was written"
    );
    assert!(
        !walked.contains(&Some(skipped)),
        "an element written out of the walk should never be moved to"
    );
    assert_eq!(
        try_presentation_focus(&mut world, &mut state, None, canvas, out_of_the_walk),
        Ok(true),
        "an element out of the walk still holds focus when it is asked for by name"
    );
}

#[test]
fn a_document_with_one_focusable_element_reports_no_move_from_it() {
    let (mut world, mut state) = mounted(concat!(
        r#"<!DOCTYPE html><html><body>"#,
        r#"<input id="only" type="text"></input>"#,
        r#"<div id="plain"></div>"#,
        r#"</body></html>"#,
    ));
    let canvas = focus_canvas();
    let only = handle(&world, &state, "only");
    assert_eq!(
        move_presentation_focus(&mut world, &mut state, None, canvas, UIFocusDirection::Next),
        Some(only)
    );
    assert_eq!(
        move_presentation_focus(&mut world, &mut state, None, canvas, UIFocusDirection::Next),
        None,
        "wrapping onto the element that already holds focus is not a move"
    );
}
