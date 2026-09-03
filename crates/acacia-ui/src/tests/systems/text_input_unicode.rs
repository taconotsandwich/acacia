fn text_event_frame(
    world: &mut World,
    position: [f32; 2],
    events: impl IntoIterator<Item = acacia_input::raw::TextInputEvent>,
) {
    {
        let input = world.resource_mut::<acacia_input::InputResource>();
        input.drive_pointer(position, &[] as &[&str]);
        input.raw_state.keyboard.begin_frame();
        for event in events {
            input.raw_state.keyboard.push_text_event(event);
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
    let initial = canvas(&world, entity).direct_text_content(input)
        .expect("committed input text");

    assert_eq!(canvas(&world, entity).selection.caret(), initial.len());

    key_frame(&mut world, [20.0, 14.0], &["Backspace"]);
    let state = canvas(&world, entity);
    assert_eq!(state.direct_text_content(input).as_deref(), Some("é"));
    assert_eq!(state.selection.caret(), "é".len());
}

#[test]
fn ime_preedit_renders_without_becoming_the_input_value() {
    use acacia_input::raw::TextInputEvent;

    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 160px; height: 28px; }
</style></head><body><input id="f"></input></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 300, 100);
    let input = node_index(&world, entity, "#f");
    pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);

    text_event_frame(
        &mut world,
        [20.0, 14.0],
        [
            TextInputEvent::CompositionEnabled,
            TextInputEvent::Preedit {
                text: "ni".to_owned(),
                selection: Some((1, 2)),
            },
        ],
    );

    {
        let state = canvas(&world, entity);
        assert_eq!(state.direct_text_content(input), None);
        let composition = state
            .text_composition
            .as_ref()
            .expect("preedit should be retained outside the DOM");
        assert_eq!(composition.display_caret(state.selection.range().start), 2);
        assert_eq!(state.selection.caret(), 0);
    }

    ui_layout_system(&mut world);
    ui_text_shaping_system(&mut world);
    ui_paint_system(&mut world);
    {
        let state = canvas(&world, entity);
        assert_eq!(
            state
                .shaped_text_keys
                .get(&input)
                .map(|key| key.text.as_str()),
            Some("ni")
        );
    }
    assert!(
        !world.resource::<UiDrawList>().text_instances.is_empty(),
        "preedit should emit visible glyph geometry"
    );

    text_event_frame(&mut world, [20.0, 14.0], []);
    assert_eq!(canvas(&world, entity).direct_text_content(input), None);
    assert!(canvas(&world, entity).text_composition.is_some());

    text_event_frame(
        &mut world,
        [20.0, 14.0],
        [TextInputEvent::Commit("你".to_owned())],
    );
    {
        let state = canvas(&world, entity);
        assert_eq!(state.direct_text_content(input).as_deref(), Some("你"));
        assert_eq!(state.selection.caret(), "你".len());
        assert!(state.text_composition.is_none());
    }

    text_event_frame(&mut world, [20.0, 14.0], []);
    assert_eq!(
        canvas(&world, entity).direct_text_content(input)
            .as_deref(),
        Some("你"),
        "a committed IME event must be applied exactly once"
    );
}

#[test]
fn disabling_ime_discards_preedit_without_committing_it() {
    use acacia_input::raw::TextInputEvent;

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
        [TextInputEvent::Preedit {
            text: "ni".to_owned(),
            selection: None,
        }],
    );
    assert!(canvas(&world, entity).text_composition.is_some());

    text_event_frame(
        &mut world,
        [20.0, 14.0],
        [TextInputEvent::CompositionDisabled],
    );
    let state = canvas(&world, entity);
    assert_eq!(
        state.direct_text_content(input).as_deref(),
        Some("seed")
    );
    assert!(state.text_composition.is_none());
    assert!(!state.shaped_text.contains_key(&input));
}
