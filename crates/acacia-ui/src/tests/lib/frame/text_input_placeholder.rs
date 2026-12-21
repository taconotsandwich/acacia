// A text input's placeholder is derived per frame from state the field already
// has -- its committed text children and its uncommitted IME composition -- and
// painted through the ordinary text path with a muted colour. These tests pin
// the states that derivation has to get right, and at every one of them that
// the hint never becomes document text, the control value, or a caret position.

const BARE_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 240px; height: 28px; color: #ff0000; }
</style></head><body><input id="f" type="text"></input></body></html>"#;

fn caret_x(world: &World, entity: acacia_core::Entity, node: acacia_core::Entity) -> f32 {
    let state = canvas(world, entity);
    let rects = &state
        .geometry_cache
        .get(node)
        .expect("painted control")
        .control_rects;
    assert_eq!(
        rects.len(),
        1,
        "a focused text input paints exactly one caret"
    );
    rects[0].position[0]
}

/// Glyphs in the frame's draw list that were painted with the muted placeholder
/// colour, anywhere on the canvas.
fn painted_muted_glyphs(world: &World) -> usize {
    world
        .resource::<UIDrawList>()
        .text_instances
        .iter()
        .filter(|glyph| is_muted(glyph))
        .count()
}

#[test]
fn focusing_an_empty_field_keeps_the_hint_and_leaves_the_caret_alone() {
    let (mut world, entity) = input_canvas(PLACEHOLDER_DOC, 300, 100);
    let input = node_index(&world, entity, "#f");
    pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
    placeholder_frame(&mut world);

    {
        let state = canvas(&world, entity);
        assert_eq!(state.focused_node, Some(input));
        assert_eq!(state.selection(&world).caret(), 0);
        assert_eq!(state.direct_text_content(&world, input), None);
    }
    let glyphs = node_glyphs(&world, entity, input);
    assert!(!glyphs.is_empty(), "focus must not clear the hint");
    assert!(glyphs.iter().all(is_muted));
    let hinted_caret = caret_x(&world, entity, input);

    // The same field with no placeholder authored: an identical caret position
    // proves the hint never reached the text the caret is measured against.
    let (mut bare_world, bare_entity) = input_canvas(BARE_DOC, 300, 100);
    let bare_input = node_index(&bare_world, bare_entity, "#f");
    pointer_frame(&mut bare_world, [20.0, 14.0], &["LeftButton"]);
    placeholder_frame(&mut bare_world);

    assert!(
        node_glyphs(&bare_world, bare_entity, bare_input).is_empty(),
        "a field with no placeholder derives nothing to paint"
    );
    assert_eq!(caret_x(&bare_world, bare_entity, bare_input), hinted_caret);
}

#[test]
fn typing_a_value_takes_the_display_back_from_the_placeholder() {
    let (mut world, entity) = input_canvas(PLACEHOLDER_DOC, 300, 100);
    let input = node_index(&world, entity, "#f");
    pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
    placeholder_frame(&mut world);
    assert!(
        painted_muted_glyphs(&world) > 0,
        "the field starts out showing its hint"
    );

    type_frame(&mut world, [20.0, 14.0], "Ada");
    placeholder_frame(&mut world);

    assert_eq!(
        canvas(&world, entity).direct_text_content(&world, input).as_deref(),
        Some("Ada")
    );
    assert_eq!(
        derived_text(&world, entity, input).as_deref(),
        Some("Ada"),
        "the value takes the display the hint had"
    );
    let glyphs = node_glyphs(&world, entity, input);
    assert!(!glyphs.is_empty(), "a populated field paints what it holds");
    assert!(
        !glyphs.iter().any(is_muted),
        "a value is not a hint: it paints at the field's own colour"
    );
    assert_eq!(
        painted_muted_glyphs(&world),
        0,
        "no muted hint survives alongside a committed value"
    );
}

#[test]
fn clearing_a_value_brings_the_placeholder_back() {
    let (mut world, entity) = input_canvas(PLACEHOLDER_DOC, 300, 100);
    let input = node_index(&world, entity, "#f");
    pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
    type_frame(&mut world, [20.0, 14.0], "A");
    placeholder_frame(&mut world);
    let valued = node_glyphs(&world, entity, input);
    assert!(
        !valued.is_empty(),
        "the value took the display from the hint"
    );
    assert!(!valued.iter().any(is_muted));

    key_frame(&mut world, [20.0, 14.0], &["Backspace"]);
    placeholder_frame(&mut world);

    {
        let state = canvas(&world, entity);
        assert!(
            state
                .direct_text_content(&world, input)
                .unwrap_or_default()
                .is_empty(),
            "backspacing the last character empties the committed value"
        );
        assert_eq!(state.selection(&world).caret(), 0);
    }
    assert_eq!(derived_text(&world, entity, input).as_deref(), Some("NAME"));
    let glyphs = node_glyphs(&world, entity, input);
    assert!(!glyphs.is_empty(), "an emptied field shows its hint again");
    assert!(glyphs.iter().all(is_muted));
}

#[test]
fn an_ime_preedit_takes_the_display_and_cancelling_it_restores_the_hint() {
    use acacia_window::WindowTextEvent;

    let (mut world, entity) = input_canvas(PLACEHOLDER_DOC, 300, 100);
    let input = node_index(&world, entity, "#f");
    pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
    text_event_frame(
        &mut world,
        [20.0, 14.0],
        [
            WindowTextEvent::CompositionStarted,
            WindowTextEvent::CompositionUpdated {
                text: "ni".to_owned(),
                selection: None,
            },
        ],
    );
    placeholder_frame(&mut world);

    assert_eq!(derived_text(&world, entity, input).as_deref(), Some("ni"));
    assert_eq!(canvas(&world, entity).direct_text_content(&world, input), None);
    let glyphs = node_glyphs(&world, entity, input);
    assert!(!glyphs.is_empty());
    assert!(
        !glyphs.iter().any(is_muted),
        "a preedit is text the user is entering, not a hint"
    );

    text_event_frame(
        &mut world,
        [20.0, 14.0],
        [WindowTextEvent::CompositionEnded],
    );
    placeholder_frame(&mut world);

    {
        let state = canvas(&world, entity);
        assert!(state.composition(&world).is_none());
        assert_eq!(state.direct_text_content(&world, input), None);
    }
    assert_eq!(derived_text(&world, entity, input).as_deref(), Some("NAME"));
    let glyphs = node_glyphs(&world, entity, input);
    assert!(
        !glyphs.is_empty() && glyphs.iter().all(is_muted),
        "cancelling a composition on an empty field restores the muted hint"
    );
}
