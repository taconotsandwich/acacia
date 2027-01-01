// -----------------------------------------------------------------------
// Text selection: where a field's caret is, and the verb that types over it
// -----------------------------------------------------------------------

/// A field holding "aéb", a read-only one, a number field, and an element
/// that is not a field.
fn selection_state() -> (World, MountedUIInstance) {
    mounted(concat!(
        r#"<!DOCTYPE html><html><body>"#,
        r#"<input id="f" type="text" value="aéb"></input>"#,
        r#"<input id="ro" type="text" value="aéb" readonly></input>"#,
        r#"<input id="digits" type="number" value="12"></input>"#,
        r#"<div id="plain">aéb</div>"#,
        r#"</body></html>"#,
    ))
}

/// The text-selection changes waiting to be published, as their fields.
fn pending_selection_fields(state: &MountedUIInstance) -> Vec<Entity> {
    state
        .pending_text_selections
        .iter()
        .map(|pending| pending.control)
        .collect()
}

/// A field nothing has edited holds a caret at the start; a selection written
/// reads back with its anchor and focus in the order they were given, so one
/// selected leftwards ends before it starts.
#[test]
fn a_text_selection_reads_back_as_its_anchor_and_focus() {
    let (mut world, mut state) = selection_state();
    let field = handle(&world, &state, "f");
    assert_eq!(presentation_text_selection(&world, &state, field), Ok((0, 0)));

    assert_eq!(
        set_presentation_text_selection(&mut world, &mut state, field, 4, 1),
        Ok(true)
    );
    assert_eq!(presentation_text_selection(&world, &state, field), Ok((4, 1)));
    let node = element_of(&world, &state, field).unwrap();
    assert_eq!(state.text_field(&world, node).unwrap().selection().range(), 1..4);
    assert_eq!(pending_selection_fields(&state), [node]);

    assert_eq!(
        set_presentation_text_selection(&mut world, &mut state, field, 4, 1),
        Ok(false),
        "the same selection moves nothing"
    );
    assert_eq!(
        set_presentation_text_selection(&mut world, &mut state, field, 3, 3),
        Ok(true)
    );
    assert_eq!(presentation_text_selection(&world, &state, field), Ok((3, 3)));
    assert_eq!(
        pending_selection_fields(&state),
        [node],
        "a field waits to be published once however often it moved"
    );
}

/// An end past the value or inside a character is refused, and only a field
/// holds a selection.
#[test]
fn a_text_selection_off_the_value_or_on_no_field_is_refused() {
    let (mut world, mut state) = selection_state();
    let field = handle(&world, &state, "f");
    let plain = handle(&world, &state, "plain");
    assert_eq!(
        set_presentation_text_selection(&mut world, &mut state, field, 0, 5),
        Err(UICommandError::WrongValueKind)
    );
    assert_eq!(
        set_presentation_text_selection(&mut world, &mut state, field, 2, 0),
        Err(UICommandError::WrongValueKind),
        "byte 2 is inside the é"
    );
    assert_eq!(presentation_text_selection(&world, &state, field), Ok((0, 0)));
    assert_eq!(
        set_presentation_text_selection(&mut world, &mut state, plain, 0, 1),
        Err(UICommandError::PropertyNotWritable)
    );
    assert_eq!(
        presentation_text_selection(&world, &state, plain),
        Err(UICommandError::WrongValueKind)
    );
}

/// Text written over a selection by a script is clamped into the value it
/// reads, so a value made shorter never answers a selection past its end.
#[test]
fn a_text_selection_reads_inside_a_value_written_since() {
    let (mut world, mut state) = selection_state();
    let field = handle(&world, &state, "f");
    set_presentation_text_selection(&mut world, &mut state, field, 0, 4).unwrap();
    set_presentation_text(&mut world, &mut state, field, "a").unwrap();
    assert_eq!(presentation_text_selection(&world, &state, field), Ok((0, 1)));
}

/// Replacing the selection types over it: the value changes, the caret lands
/// after what was put in, and the change is published as typing's is.
#[test]
fn replacing_the_selection_types_over_it_and_publishes_the_text() {
    let (mut world, mut state) = selection_state();
    let field = handle(&world, &state, "f");
    let node = element_of(&world, &state, field).unwrap();
    let mut queue = acacia_events::EngineEventQueue::new();
    let canvas = state.canvas();
    set_presentation_text_selection(&mut world, &mut state, field, 1, 3).unwrap();
    state.pending_text_selections.clear();

    assert_eq!(
        try_presentation_replace_selection(
            &mut world,
            &mut state,
            Some(&mut crate::action_events::UIActionSink::new(&mut queue)),
            canvas,
            field,
            "ee",
        ),
        Ok(true)
    );
    assert_eq!(presentation_text(&world, &state, field).unwrap(), "aeeb");
    assert_eq!(presentation_text_selection(&world, &state, field), Ok((3, 3)));
    let edits: Vec<_> = queue
        .ui_actions()
        .iter()
        .map(|record| (record.event.what(), record.event.edited()))
        .collect();
    assert_eq!(
        edits,
        [(
            (UIEventId::Input, UIEventPhase::End),
            Some(acacia_ui_api::UIPropertyId::TEXT)
        )]
    );
    assert!(
        state
            .pending_text_selections
            .iter()
            .all(|pending| pending.control != node || pending.edited),
        "a caret an edit moved is reported by the text change alone"
    );
}

/// The field's own rules hold for the verb: read-only takes nothing, a filter
/// refuses a value it does not accept, and an element that is not a field is
/// refused.
#[test]
fn replacing_the_selection_keeps_the_field_rules() {
    let (mut world, mut state) = selection_state();
    let canvas = state.canvas();
    let read_only = handle(&world, &state, "ro");
    let digits = handle(&world, &state, "digits");
    let plain = handle(&world, &state, "plain");
    assert_eq!(
        try_presentation_replace_selection(&mut world, &mut state, None, canvas, read_only, "x"),
        Ok(false)
    );
    assert_eq!(presentation_text(&world, &state, read_only).unwrap(), "aéb");
    assert_eq!(
        try_presentation_replace_selection(&mut world, &mut state, None, canvas, digits, "x"),
        Ok(false)
    );
    assert_eq!(
        try_presentation_replace_selection(&mut world, &mut state, None, canvas, digits, "3"),
        Ok(true)
    );
    assert_eq!(presentation_text(&world, &state, digits).unwrap(), "312");
    assert_eq!(
        try_presentation_replace_selection(&mut world, &mut state, None, canvas, plain, "x"),
        Err(UICommandError::PropertyNotWritable)
    );
}

/// The verb fills a field only to its `maxlength`, as typing does.
#[test]
fn replacing_the_selection_fills_a_field_only_to_its_maxlength() {
    let (mut world, mut state) = mounted(
        r#"<!DOCTYPE html><html><body><input id="short" type="text" value="ab" maxlength="3"></input></body></html>"#,
    );
    let short = handle(&world, &state, "short");
    let canvas = state.canvas();
    set_presentation_text_selection(&mut world, &mut state, short, 2, 2).unwrap();
    assert_eq!(
        try_presentation_replace_selection(&mut world, &mut state, None, canvas, short, "cde"),
        Ok(true)
    );
    assert_eq!(presentation_text(&world, &state, short).unwrap(), "abc");
    assert_eq!(
        try_presentation_replace_selection(&mut world, &mut state, None, canvas, short, "d"),
        Ok(false),
        "a full field takes nothing more"
    );
}

/// A field holding "a😀é": 1, 4 and 2 bytes, 1, 2 and 1 UTF-16 units.
fn astral_state() -> (World, MountedUIInstance) {
    mounted(concat!(
        r#"<!DOCTYPE html><html><head><style>.hot { color: red }</style></head><body>"#,
        r#"<input id="f" type="text" value="a😀é"></input><div id="plain">a</div>"#,
        r#"</body></html>"#,
    ))
}

#[test]
fn a_utf16_selection_lands_on_the_bytes_of_the_same_characters() {
    let (mut world, mut state) = astral_state();
    let field = handle(&world, &state, "f");
    for (utf16, bytes) in [((3, 1), (5, 1)), ((0, 4), (0, 7)), ((4, 4), (7, 7))] {
        assert_eq!(
            set_presentation_text_selection_utf16(&mut world, &mut state, field, utf16.0, utf16.1),
            Ok(true)
        );
        assert_eq!(presentation_text_selection(&world, &state, field), Ok(bytes));
        assert_eq!(presentation_text_selection_utf16(&world, &state, field), Ok(utf16));
    }
}

#[test]
fn a_utf16_position_that_is_no_character_boundary_is_refused() {
    let (mut world, mut state) = astral_state();
    let field = handle(&world, &state, "f");
    set_presentation_text_selection_utf16(&mut world, &mut state, field, 1, 1).unwrap();
    for (anchor, focus) in [(2, 0), (0, 2), (5, 0), (0, 5)] {
        assert_eq!(
            set_presentation_text_selection_utf16(&mut world, &mut state, field, anchor, focus),
            Err(UICommandError::WrongValueKind),
            "{anchor}, {focus}"
        );
    }
    assert_eq!(presentation_text_selection_utf16(&world, &state, field), Ok((1, 1)));
    let plain = handle(&world, &state, "plain");
    assert_eq!(
        set_presentation_text_selection_utf16(&mut world, &mut state, plain, 9, 9),
        Err(UICommandError::PropertyNotWritable)
    );
}

#[test]
fn utf16_ranges_land_on_the_bytes_of_the_same_characters() {
    let (mut world, mut state) = astral_state();
    let field = handle(&world, &state, "f");
    let ranges = [(0..1, "hot"), (1..3, "hot"), (3..4, "hot")];
    assert_eq!(
        set_presentation_text_ranges_utf16(&mut world, &mut state, field, &ranges),
        Ok(true)
    );
    let node = element_of(&world, &state, field).unwrap();
    let sources: Vec<_> = world
        .get::<crate::components::UIControlState>(node)
        .unwrap()
        .text_ranges
        .iter()
        .map(|range| range.source.clone())
        .collect();
    assert_eq!(sources, [0..1, 1..5, 5..7]);
    for (start, end) in [(0, 2), (3, 9), (3, 1)] {
        assert_eq!(
            set_presentation_text_ranges_utf16(&mut world, &mut state, field, &[(start..end, "hot")]),
            Err(UICommandError::WrongValueKind)
        );
    }
}
