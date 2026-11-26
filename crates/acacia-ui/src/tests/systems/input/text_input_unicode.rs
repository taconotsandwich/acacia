pub(in crate::systems) fn text_event_frame(
    world: &mut World,
    position: [f32; 2],
    events: impl IntoIterator<Item = acacia_window::WindowTextEvent>,
) {
    drive_window_pointer(world, position, &[]);
    {
        for event in events {
            window_text(world, PRIMARY_WINDOW_ID, event);
        }
    }
    ui_input_system(world);
}

#[test]
fn native_text_input_caret_is_a_utf8_grapheme_position() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 240px; height: 28px; }
</style></head><body><input id="f"></input></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 300, 100);
    let input = node_index(&world, entity, "#f");
    pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
    type_frame(&mut world, [20.0, 14.0], "é👨‍👩‍👧‍👦");
    let initial = canvas(&world, entity)
        .direct_text_content(input)
        .expect("committed input text");

    assert_eq!(canvas(&world, entity).selection().caret(), initial.len());

    key_frame(&mut world, [20.0, 14.0], &["Backspace"]);
    let state = canvas(&world, entity);
    assert_eq!(state.direct_text_content(input).as_deref(), Some("é"));
    assert_eq!(state.selection().caret(), "é".len());
}

#[test]
fn disabling_ime_discards_preedit_without_committing_it() {
    use acacia_window::WindowTextEvent;

    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 160px; height: 28px; }
</style></head><body><input id="f"></input></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 300, 100);
    let input = node_index(&world, entity, "#f");
    pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
    type_frame(&mut world, [20.0, 14.0], "seed");
    text_event_frame(
        &mut world,
        [20.0, 14.0],
        [WindowTextEvent::CompositionUpdated {
            text: "ni".to_owned(),
            selection: None,
        }],
    );
    assert!(canvas(&world, entity).composition().is_some());

    text_event_frame(
        &mut world,
        [20.0, 14.0],
        [WindowTextEvent::CompositionEnded],
    );
    let state = canvas(&world, entity);
    assert_eq!(state.direct_text_content(input).as_deref(), Some("seed"));
    assert!(state.composition().is_none());
    assert!(!state.shaped_text.contains_key(&input));
}
