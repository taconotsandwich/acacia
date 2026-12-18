#[test]
fn ime_preedit_renders_without_becoming_the_input_value() {
    use acacia_window::WindowTextEvent;

    let doc = r#"<!DOCTYPE html><html><head><style>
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
            WindowTextEvent::CompositionStarted,
            WindowTextEvent::CompositionUpdated {
                text: "ni".to_owned(),
                selection: Some((1, 2)),
            },
        ],
    );

    {
        let state = canvas(&world, entity);
        assert_eq!(state.direct_text_content(input), None);
        let composition = state
            .composition()
            .expect("preedit should be retained outside the DOM");
        assert_eq!(
            composition.display_caret(state.selection().range().start),
            2
        );
        assert_eq!(state.selection().caret(), 0);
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
        !world.resource::<UIDrawList>().text_instances.is_empty(),
        "preedit should emit visible glyph geometry"
    );

    text_event_frame(&mut world, [20.0, 14.0], []);
    assert_eq!(canvas(&world, entity).direct_text_content(input), None);
    assert!(canvas(&world, entity).composition().is_some());

    text_event_frame(
        &mut world,
        [20.0, 14.0],
        [WindowTextEvent::Committed("你".to_owned())],
    );
    {
        let state = canvas(&world, entity);
        assert_eq!(state.direct_text_content(input).as_deref(), Some("你"));
        assert_eq!(state.selection().caret(), "你".len());
        assert!(state.composition().is_none());
    }

    text_event_frame(&mut world, [20.0, 14.0], []);
    assert_eq!(
        canvas(&world, entity).direct_text_content(input).as_deref(),
        Some("你"),
        "a committed IME event must be applied exactly once"
    );
}
