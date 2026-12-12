// Copy, cut and paste, and the word steps that pick out what they act on. The
// platform clipboard is asked rather than commanded, so a paste is only half a
// frame's work: these tests drive the request and the answer separately, and
// check that a field which cannot hand its text over does not lose it either.

const READONLY_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 240px; height: 28px; color: #ff0000; }
</style></head><body><input id="f" type="text" readonly="true"></input></body></html>"#;

const SECRET_DOC: &str = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 240px; height: 28px; color: #ff0000; }
</style></head><body><input id="f" type="password"></input></body></html>"#;

/// A focused field already holding `value`, written in rather than typed, so a
/// field that refuses typing can still be tested against text it holds.
fn seeded_field(doc: &str, value: &str) -> (World, acacia_core::Entity, u32) {
    let (mut world, entity) = input_canvas(doc, 300, 100);
    let input = node_index(&world, entity, "#f");
    world
        .resource_mut::<UiDocumentStore>()
        .get_mut(entity)
        .expect("the canvas is mounted")
        .live_node_mut(input)
        .expect("input is live")
        .write_text(value)
        .expect("an input holds its own text");
    placeholder_frame(&mut world);
    pointer_frame(&mut world, IN_FIELD, &["LeftButton"]);
    pointer_frame(&mut world, IN_FIELD, &[]);
    placeholder_frame(&mut world);
    (world, entity, input)
}

/// Put the caret at the end and select everything back to the start.
fn select_all(world: &mut World) {
    tap_keys(world, &[], &["End"]);
    tap_keys(world, &["ShiftLeft"], &["Home"]);
}

/// The clipboard reads this world has asked its window for, in order.
fn clipboard_reads(world: &World) -> Vec<acacia_window::WindowClipboardRequestId> {
    world
        .resource::<acacia_window::WindowCommands>()
        .queue
        .iter()
        .filter_map(|command| match command {
            acacia_window::WindowCommand::ReadClipboardText { request, .. } => Some(*request),
            _ => None,
        })
        .collect()
}

/// The texts this world has asked its window to put on the clipboard.
fn clipboard_writes(world: &World) -> Vec<String> {
    world
        .resource::<acacia_window::WindowCommands>()
        .queue
        .iter()
        .filter_map(|command| match command {
            acacia_window::WindowCommand::WriteClipboardText { text, .. } => Some(text.clone()),
            _ => None,
        })
        .collect()
}

/// Answer an outstanding request the way the platform would, then run the frame
/// that delivers it.
fn answer_clipboard(
    world: &mut World,
    request: acacia_window::WindowClipboardRequestId,
    outcome: acacia_window::WindowClipboardOutcome,
) {
    // A backend reports an answer into the frame that will read it, and a frame
    // begins when the window reports its pointer, so the order is the loop's:
    // begin the frame, deliver the answer, then run the systems over it.
    drive_window_pointer(world, IN_FIELD, &[]);
    world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .ingest(&acacia_window::WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind: acacia_window::WindowEventKind::Clipboard(acacia_window::WindowClipboardResult {
                request,
                outcome,
            }),
        });
    window_keys(world, PRIMARY_WINDOW_ID, &[]);
    interaction_frame(world);
}

/// How many text edits (`input` or `change`) were published since `cursor`.
fn text_changes(world: &World, cursor: u64) -> usize {
    world
        .resource::<acacia_events::EngineEventQueue>()
        .ui_actions()
        .iter()
        .filter(|record| record.event.sequence >= cursor)
        .filter(|record| record.event.edited() == Some(UiPropertyId::TEXT))
        .count()
}

/// The one request a paste opened.
fn only_read(world: &World) -> acacia_window::WindowClipboardRequestId {
    let reads = clipboard_reads(world);
    assert_eq!(reads.len(), 1, "a paste asks the window exactly once");
    reads[0]
}

#[test]
fn copying_hands_the_selection_to_the_window_and_leaves_the_field_alone() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "abcdef");
    tap_keys(&mut world, &["ShiftLeft"], &["ArrowLeft"]);
    tap_keys(&mut world, &["ShiftLeft"], &["ArrowLeft"]);
    tap_keys(&mut world, &[EDIT_ACCELERATOR], &["KeyC"]);

    assert_eq!(clipboard_writes(&world), vec!["ef".to_owned()]);
    assert_eq!(field_text(&world, entity, input), "abcdef");
    assert_eq!(
        canvas(&world, entity).selection().range(),
        4..6,
        "a copy leaves the selection where it found it"
    );
}

#[test]
fn cutting_hands_the_selection_over_and_takes_it_out_of_the_field() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "abcdef");
    let cursor = world.resource::<acacia_events::EngineEventQueue>().ui_next_cursor();
    select_all(&mut world);
    tap_keys(&mut world, &[EDIT_ACCELERATOR], &["KeyX"]);

    assert_eq!(clipboard_writes(&world), vec!["abcdef".to_owned()]);
    assert_eq!(field_text(&world, entity, input), "");
    let selection = canvas(&world, entity).selection();
    assert!(
        selection.is_empty() && selection.caret() == 0,
        "the caret is left where the text was taken from"
    );
    assert_eq!(
        text_changes(&world, cursor),
        1,
        "a cut reports the change once, like any other edit"
    );
}

#[test]
fn pasting_asks_the_window_and_applies_the_answer_when_it_arrives() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "ab");
    let cursor = world.resource::<acacia_events::EngineEventQueue>().ui_next_cursor();
    tap_keys(&mut world, &[EDIT_ACCELERATOR], &["KeyV"]);
    let request = only_read(&world);
    assert_eq!(
        field_text(&world, entity, input),
        "ab",
        "nothing changes until the platform answers"
    );

    answer_clipboard(
        &mut world,
        request,
        acacia_window::WindowClipboardOutcome::Text("XY".to_owned()),
    );
    assert_eq!(field_text(&world, entity, input), "abXY");
    let selection = canvas(&world, entity).selection();
    assert!(
        selection.is_empty() && selection.caret() == 4,
        "the caret follows what was pasted"
    );
    assert_eq!(text_changes(&world, cursor), 1);

    // The answer is spent: a later frame must not paste it a second time.
    key_frame(&mut world, IN_FIELD, &[]);
    assert_eq!(field_text(&world, entity, input), "abXY");
}

#[test]
fn a_paste_replaces_what_is_selected() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "abcdef");
    tap_keys(&mut world, &["ShiftLeft"], &["ArrowLeft"]);
    tap_keys(&mut world, &["ShiftLeft"], &["ArrowLeft"]);
    tap_keys(&mut world, &[EDIT_ACCELERATOR], &["KeyV"]);
    let request = only_read(&world);
    answer_clipboard(
        &mut world,
        request,
        acacia_window::WindowClipboardOutcome::Text("Z".to_owned()),
    );
    assert_eq!(field_text(&world, entity, input), "abcdZ");
}

#[test]
fn an_answer_that_arrives_after_focus_moved_on_is_dropped() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 120px; height: 28px; }
#g { width: 120px; height: 28px; }
</style></head><body><input id="f"></input><input id="g"></input></body></html>"#;
    let (mut world, entity, input) = field_holding(doc, "ab");
    tap_keys(&mut world, &[EDIT_ACCELERATOR], &["KeyV"]);
    let request = only_read(&world);

    let other = node_index(&world, entity, "#g");
    pointer_frame(&mut world, [180.0, 14.0], &["LeftButton"]);
    pointer_frame(&mut world, [180.0, 14.0], &[]);
    assert_eq!(canvas(&world, entity).focused_node, Some(other));

    answer_clipboard(
        &mut world,
        request,
        acacia_window::WindowClipboardOutcome::Text("XY".to_owned()),
    );
    assert_eq!(
        field_text(&world, entity, input),
        "ab",
        "the field that asked is no longer listening"
    );
    assert_eq!(
        field_text(&world, entity, other),
        "",
        "and the answer must not land in whatever is focused now"
    );
}

#[test]
fn a_pasted_line_break_becomes_a_space_in_a_single_line_field() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "");
    tap_keys(&mut world, &[EDIT_ACCELERATOR], &["KeyV"]);
    let request = only_read(&world);
    answer_clipboard(
        &mut world,
        request,
        acacia_window::WindowClipboardOutcome::Text("one\r\ntwo\tthree".to_owned()),
    );
    assert_eq!(field_text(&world, entity, input), "one two three");
}

#[test]
fn an_empty_clipboard_leaves_the_selection_alone() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "abcdef");
    select_all(&mut world);
    tap_keys(&mut world, &[EDIT_ACCELERATOR], &["KeyV"]);
    let request = only_read(&world);
    answer_clipboard(
        &mut world,
        request,
        acacia_window::WindowClipboardOutcome::Empty,
    );
    assert_eq!(
        field_text(&world, entity, input),
        "abcdef",
        "a paste of nothing must not delete what was selected"
    );
    assert_eq!(canvas(&world, entity).selection().range(), 0..6);
}

#[test]
fn a_read_only_field_copies_but_neither_cuts_nor_takes_typing() {
    let (mut world, entity, input) = seeded_field(READONLY_DOC, "abcdef");
    select_all(&mut world);
    assert_eq!(
        canvas(&world, entity).selection().range(),
        0..6,
        "read-only still navigates and selects"
    );

    tap_keys(&mut world, &[EDIT_ACCELERATOR], &["KeyC"]);
    assert_eq!(clipboard_writes(&world), vec!["abcdef".to_owned()]);

    tap_keys(&mut world, &[EDIT_ACCELERATOR], &["KeyX"]);
    assert_eq!(
        clipboard_writes(&world),
        vec!["abcdef".to_owned()],
        "a cut it cannot finish hands nothing over either"
    );
    assert_eq!(field_text(&world, entity, input), "abcdef");

    tap_keys(&mut world, &[EDIT_ACCELERATOR], &["KeyV"]);
    assert!(
        clipboard_reads(&world).is_empty(),
        "a field that cannot change never asks for the clipboard"
    );

    type_frame(&mut world, IN_FIELD, "z");
    key_frame(&mut world, IN_FIELD, &[]);
    tap_keys(&mut world, &[], &["Backspace"]);
    assert_eq!(field_text(&world, entity, input), "abcdef");
}

#[test]
fn read_only_binding_preserves_copy_and_applies_to_pending_paste() {
    let doc = READONLY_DOC.replace("readonly=\"true\"", "acacia-bind-readonly=\"locked\"");
    let (mut world, entity, input) = seeded_field(&doc, "abcdef");
    tap_keys(&mut world, &[EDIT_ACCELERATOR], &["KeyV"]);
    let request = only_read(&world);
    let bind = |world: &mut World, locked| {
        acacia_ui_mount::set_presentation_binding(
            world
                .resource_mut::<UiDocumentStore>()
                .get_mut(entity)
                .unwrap(),
            acacia_ui_api::UiBindingId::from_name("locked"),
            acacia_ui_mount::UiBindingValue::boolean(locked),
        )
        .unwrap();
    };
    bind(&mut world, true);
    answer_clipboard(
        &mut world,
        request,
        acacia_window::WindowClipboardOutcome::Text("replacement".into()),
    );
    assert_eq!(field_text(&world, entity, input), "abcdef");
    select_all(&mut world);
    tap_keys(&mut world, &[EDIT_ACCELERATOR], &["KeyC"]);
    assert_eq!(clipboard_writes(&world), vec!["abcdef"]);
    type_frame(&mut world, IN_FIELD, "ignored");
    assert_eq!(field_text(&world, entity, input), "abcdef");
    assert_eq!(canvas(&world, entity).focused_node, Some(input));
    bind(&mut world, false);
    type_frame(&mut world, IN_FIELD, "changed");
    assert_eq!(field_text(&world, entity, input), "changed");
}

#[test]
fn digit_only_fields_filter_typing_and_pending_paste_after_a_binding_change() {
    for attribute in ["inputmode=\"numeric\"", "acacia-bind-inputmode=\"digits\""] {
        let doc = READONLY_DOC.replace("readonly=\"true\"", attribute);
        let (mut world, entity, input) = seeded_field(&doc, "42");
        let bind = |world: &mut World, digits| {
            acacia_ui_mount::set_presentation_binding(
                world
                    .resource_mut::<UiDocumentStore>()
                    .get_mut(entity)
                    .unwrap(),
                acacia_ui_api::UiBindingId::from_name("digits"),
                acacia_ui_mount::UiBindingValue::text((if digits { "numeric" } else { "text" }).to_owned()),
            )
            .unwrap();
        };
        let dynamic = attribute.starts_with("acacia-bind");
        select_all(&mut world);
        tap_keys(&mut world, &[EDIT_ACCELERATOR], &["KeyV"]);
        let request = only_read(&world);
        if dynamic {
            bind(&mut world, true);
        }
        answer_clipboard(
            &mut world,
            request,
            acacia_window::WindowClipboardOutcome::Text("-12".into()),
        );
        assert_eq!(field_text(&world, entity, input), "42");
        type_frame(&mut world, IN_FIELD, "12.5");
        assert_eq!(field_text(&world, entity, input), "42");
        assert_eq!(canvas(&world, entity).selection().range(), 0..2);
        type_frame(&mut world, IN_FIELD, "18446744073709551615");
        assert_eq!(field_text(&world, entity, input), "18446744073709551615");
        select_all(&mut world);
        tap_keys(&mut world, &[EDIT_ACCELERATOR], &["KeyC"]);
        assert_eq!(clipboard_writes(&world), vec!["18446744073709551615"]);
        if dynamic {
            bind(&mut world, false);
            type_frame(&mut world, IN_FIELD, "-7");
            assert_eq!(field_text(&world, entity, input), "-7");
        } else {
            tap_keys(&mut world, &[], &["Backspace"]);
            assert_eq!(field_text(&world, entity, input), "");
        }
    }
}

#[test]
fn a_password_field_never_hands_its_value_to_the_clipboard() {
    let (mut world, entity, input) = seeded_field(SECRET_DOC, "hunter2");
    select_all(&mut world);

    tap_keys(&mut world, &[EDIT_ACCELERATOR], &["KeyC"]);
    tap_keys(&mut world, &[EDIT_ACCELERATOR], &["KeyX"]);
    assert!(
        clipboard_writes(&world).is_empty(),
        "neither copy nor cut may put a secret on the clipboard"
    );
    assert_eq!(
        field_text(&world, entity, input),
        "hunter2",
        "and a cut that could not copy must not delete"
    );

    tap_keys(&mut world, &[EDIT_ACCELERATOR], &["KeyV"]);
    let request = only_read(&world);
    answer_clipboard(
        &mut world,
        request,
        acacia_window::WindowClipboardOutcome::Text("new".to_owned()),
    );
    assert_eq!(
        field_text(&world, entity, input),
        "new",
        "a secret can still be replaced"
    );
}

#[test]
fn a_window_with_no_clipboard_refuses_the_whole_exchange() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "abcdef");
    world.remove_resource::<acacia_window::WindowInputFrames>();
    select_all(&mut world);

    tap_keys(&mut world, &[EDIT_ACCELERATOR], &["KeyX"]);
    assert!(clipboard_writes(&world).is_empty());
    assert_eq!(
        field_text(&world, entity, input),
        "abcdef",
        "with nowhere to hand the text, the cut takes nothing away"
    );
}

#[test]
fn control_turns_the_arrows_and_backspace_into_word_steps() {
    let (mut world, entity, input) = field_holding(SELECTION_DOC, "one two three");
    tap_keys(&mut world, &[WORD_MODIFIER], &["ArrowLeft"]);
    assert_eq!(
        canvas(&world, entity).selection().caret(),
        8,
        "control walks the caret to the start of the last word"
    );

    tap_keys(&mut world, &[WORD_MODIFIER, "ShiftLeft"], &["ArrowLeft"]);
    assert_eq!(canvas(&world, entity).selection().range(), 4..8);

    tap_keys(&mut world, &[WORD_MODIFIER], &["ArrowRight"]);
    assert_eq!(
        canvas(&world, entity).selection().caret(),
        7,
        "a word key steps from the caret the selection left, not from its far edge"
    );

    tap_keys(&mut world, &[], &["End"]);
    tap_keys(&mut world, &[WORD_MODIFIER], &["Backspace"]);
    assert_eq!(field_text(&world, entity, input), "one two ");
}
