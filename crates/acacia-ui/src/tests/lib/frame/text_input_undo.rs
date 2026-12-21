// Undo and redo. What one press takes back is a transaction, and what joins a
// transaction is decided by the edits themselves: typing joins typing while the
// caret carries on, anything that arrives whole stands alone, and a field only
// ever steps back through its own edits.

/// Type `text` as one keystroke, then run an empty keyboard frame so a later
/// pointer frame does not deliver the same characters a second time.
fn type_key(world: &mut World, text: &str) {
    type_frame(world, IN_FIELD, text);
    key_frame(world, IN_FIELD, &[]);
}

fn undo(world: &mut World) {
    tap_keys(world, &[EDIT_ACCELERATOR], &["KeyZ"]);
}

fn redo(world: &mut World) {
    tap_keys(world, &[EDIT_ACCELERATOR, "ShiftLeft"], &["KeyZ"]);
}

#[test]
fn a_run_of_typing_steps_back_in_one_press_and_forward_again() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "");
    let cursor = world.resource::<acacia_events::EngineEventQueue>().next_cursor();
    type_key(&mut world, "a");
    type_key(&mut world, "b");
    type_key(&mut world, "c");
    assert_eq!(field_text(&world, entity, input), "abc");

    undo(&mut world);
    assert_eq!(
        field_text(&world, entity, input),
        "",
        "three keystrokes in a row are one thing to take back"
    );
    assert_eq!(canvas(&world, entity).selection(&world).caret(), 0);

    redo(&mut world);
    assert_eq!(field_text(&world, entity, input), "abc");
    assert_eq!(canvas(&world, entity).selection(&world).caret(), 3);
    assert_eq!(
        text_changes(&world, cursor),
        5,
        "each keystroke and each step reports the field's new text"
    );
}

#[test]
fn control_y_steps_forward_as_well() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "");
    type_key(&mut world, "ab");
    undo(&mut world);
    assert_eq!(field_text(&world, entity, input), "");

    tap_keys(&mut world, &[EDIT_ACCELERATOR], &["KeyY"]);
    assert_eq!(field_text(&world, entity, input), "ab");
}

#[test]
fn a_click_between_keystrokes_makes_two_transactions() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "");
    type_key(&mut world, "a");
    type_key(&mut world, "b");

    pointer_frame(&mut world, [0.0, 14.0], &["LeftButton"]);
    pointer_frame(&mut world, [0.0, 14.0], &[]);
    assert_eq!(canvas(&world, entity).selection(&world).caret(), 0);
    type_key(&mut world, "z");
    assert_eq!(field_text(&world, entity, input), "zab");

    undo(&mut world);
    assert_eq!(
        field_text(&world, entity, input),
        "ab",
        "the caret moved, so what was typed after it is its own transaction"
    );
    undo(&mut world);
    assert_eq!(field_text(&world, entity, input), "");
}

#[test]
fn deleting_steps_back_separately_from_the_typing_before_it() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "");
    type_key(&mut world, "a");
    type_key(&mut world, "b");
    tap_keys(&mut world, &[], &["Backspace"]);
    tap_keys(&mut world, &[], &["Backspace"]);
    assert_eq!(field_text(&world, entity, input), "");

    undo(&mut world);
    assert_eq!(
        field_text(&world, entity, input),
        "ab",
        "both backspaces come back together"
    );
    undo(&mut world);
    assert_eq!(field_text(&world, entity, input), "");
}

#[test]
fn a_replaced_selection_steps_back_with_what_it_replaced() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "abcdef");
    tap_keys(&mut world, &["ShiftLeft"], &["ArrowLeft"]);
    tap_keys(&mut world, &["ShiftLeft"], &["ArrowLeft"]);
    type_key(&mut world, "Z");
    assert_eq!(field_text(&world, entity, input), "abcdZ");

    undo(&mut world);
    assert_eq!(field_text(&world, entity, input), "abcdef");
    assert_eq!(
        canvas(&world, entity).selection(&world).range(),
        4..6,
        "and with it selected again, as it was when it was replaced"
    );
}

#[test]
fn typing_after_a_step_back_abandons_the_way_forward() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "");
    type_key(&mut world, "ab");
    undo(&mut world);
    type_key(&mut world, "z");
    assert_eq!(field_text(&world, entity, input), "z");

    redo(&mut world);
    assert_eq!(
        field_text(&world, entity, input),
        "z",
        "there is no way forward to a state the field left behind"
    );
}

#[test]
fn a_paste_steps_back_in_one_press() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "");
    type_key(&mut world, "ab");
    tap_keys(&mut world, &[EDIT_ACCELERATOR], &["KeyV"]);
    let request = only_read(&world);
    answer_clipboard(
        &mut world,
        request,
        acacia_window::WindowClipboardOutcome::Text("XY".to_owned()),
    );
    assert_eq!(field_text(&world, entity, input), "abXY");

    undo(&mut world);
    assert_eq!(
        field_text(&world, entity, input),
        "ab",
        "what arrived whole goes back whole"
    );
    undo(&mut world);
    assert_eq!(field_text(&world, entity, input), "");
}

#[test]
fn a_cut_steps_back_in_one_press() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "abcdef");
    select_all(&mut world);
    tap_keys(&mut world, &[EDIT_ACCELERATOR], &["KeyX"]);
    assert_eq!(field_text(&world, entity, input), "");

    undo(&mut world);
    assert_eq!(field_text(&world, entity, input), "abcdef");
    assert_eq!(canvas(&world, entity).selection(&world).range(), 0..6);
}

#[test]
fn each_field_steps_back_through_its_own_edits() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 120px; height: 28px; }
#g { width: 120px; height: 28px; }
</style></head><body><input id="f"></input><input id="g"></input></body></html>"#;
    let (mut world, entity, first) = field_holding(doc, "");
    type_key(&mut world, "one");

    let second = node_index(&world, entity, "#g");
    pointer_frame(&mut world, [180.0, 14.0], &["LeftButton"]);
    pointer_frame(&mut world, [180.0, 14.0], &[]);
    type_key(&mut world, "two");

    undo(&mut world);
    assert_eq!(field_text(&world, entity, second), "");
    assert_eq!(
        field_text(&world, entity, first),
        "one",
        "a step back in one field must not reach into another"
    );

    pointer_frame(&mut world, IN_FIELD, &["LeftButton"]);
    pointer_frame(&mut world, IN_FIELD, &[]);
    undo(&mut world);
    assert_eq!(field_text(&world, entity, first), "");
}

#[test]
fn focus_leaving_a_field_ends_the_run_it_had_open() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 120px; height: 28px; }
#g { width: 120px; height: 28px; }
</style></head><body><input id="f"></input><input id="g"></input></body></html>"#;
    let (mut world, entity, first) = field_holding(doc, "");
    type_key(&mut world, "ab");

    pointer_frame(&mut world, [180.0, 14.0], &["LeftButton"]);
    pointer_frame(&mut world, [180.0, 14.0], &[]);
    // Back to the first field, with the caret where it was left.
    tap_keys(&mut world, &[], &["End"]);
    pointer_frame(&mut world, IN_FIELD, &["LeftButton"]);
    pointer_frame(&mut world, IN_FIELD, &[]);
    tap_keys(&mut world, &[], &["End"]);
    type_key(&mut world, "c");
    assert_eq!(field_text(&world, entity, first), "abc");

    undo(&mut world);
    assert_eq!(
        field_text(&world, entity, first),
        "ab",
        "typing resumed after focus came back is a transaction of its own"
    );
}

#[test]
fn text_written_into_a_field_is_not_a_transaction() {
    let (mut world, entity, input) = seeded_field(READONLY_DOC, "abcdef");
    undo(&mut world);
    assert_eq!(
        field_text(&world, entity, input),
        "abcdef",
        "a value the field was given is not an edit the user can take back"
    );
}
