fn variant_document(field: &str) -> String {
    format!(
        r#"<!DOCTYPE html><html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }}
#f {{ width: 240px; height: 80px; color: #ff0000; }}
</style></head><body>{field}</body></html>"#
    )
}

fn action_count(world: &World, cursor: u64, kind: (UIEventId, UIEventPhase)) -> usize {
    world
        .resource::<acacia_events::EngineEventQueue>()
        .ui_actions()
        .iter()
        .filter(|record| record.event.sequence >= cursor && record.event.what() == kind)
        .count()
}

/// How many changes of `property` were published from `cursor` on.
fn change_count(world: &World, cursor: u64, property: UIPropertyId) -> usize {
    world
        .resource::<acacia_events::EngineEventQueue>()
        .ui_actions()
        .iter()
        .filter(|record| record.event.sequence >= cursor)
        .filter(|record| record.event.changed() == Some(property))
        .count()
}

#[test]
fn password_concealment_keeps_source_caret_and_semantic_value_separate() {
    let doc = variant_document(r#"<input id="f" type="password" placeholder="Password">"#);
    let (mut world, entity, input) = field_holding(&doc, "a世e\u{301}");
    assert_eq!(field_text(&world, entity, input), "a世e\u{301}");
    assert_eq!(canvas(&world, entity).shaped_text_key(&world, input).unwrap().text, "•••");
    let semantics = canvas(&world, entity).derive_semantics(&world);
    let field = semantics
        .nodes
        .iter()
        .find(|node| node.node == input)
        .unwrap();
    assert_eq!(
        field.value,
        acacia_ui_mount::semantics::UISemanticValue::Text("•••".into())
    );
    tap_keys(&mut world, &[], &["Home"]);
    tap_keys(&mut world, &[], &["ArrowRight"]);
    tap_keys(&mut world, &[], &["ArrowRight"]);
    placeholder_frame(&mut world);
    let x = control_rects(&world, entity, input)
        .last()
        .unwrap()
        .position[0];
    tap_keys(&mut world, &[], &["End"]);
    pointer_frame(&mut world, [x, 14.0], &["LeftButton"]);
    assert_eq!(canvas(&world, entity).selection(&world).caret(), 4);
    assert_eq!(field_text(&world, entity, input), "a世e\u{301}");
}

#[test]
fn textarea_enter_edits_and_control_enter_submits_the_multiline_value() {
    let doc = variant_document(r#"<textarea id="f" command="--save"></textarea>"#);
    let (mut world, entity, input) = field_holding(&doc, "first");
    let cursor = world.resource::<acacia_events::EngineEventQueue>().next_cursor();
    tap_keys(&mut world, &[], &["Enter"]);
    type_key(&mut world, "second");
    assert_eq!(field_text(&world, entity, input), "first\nsecond");
    assert_eq!(action_count(&world, cursor, (UIEventId::Submit, UIEventPhase::End)), 0);
    placeholder_frame(&mut world);
    let first_line = canvas(&world, entity).shaped_text(&world, input).unwrap().lines[0].top;
    let caret = control_rects(&world, entity, input)
        .last()
        .unwrap()
        .position;
    assert!(caret[1] > first_line);
    tap_keys(&mut world, &[], &["ArrowUp"]);
    assert_eq!(canvas(&world, entity).selection(&world).caret(), 5);
    tap_keys(&mut world, &["ControlLeft"], &["Enter"]);
    assert_eq!(action_count(&world, cursor, (UIEventId::Submit, UIEventPhase::End)), 1);
    assert_eq!(field_text(&world, entity, input), "first\nsecond");
}

#[test]
fn multiline_caret_hit_testing_uses_each_visual_lines_alignment() {
    let doc = variant_document(r#"<textarea id="f" style="text-align: center"></textarea>"#);
    let (mut world, entity, input) = field_holding(&doc, "MMMM\nx");
    let caret = control_rects(&world, entity, input)
        .last()
        .unwrap()
        .position;
    tap_keys(&mut world, &[], &["Home"]);
    pointer_frame(&mut world, [caret[0], caret[1] + 3.0], &["LeftButton"]);
    assert_eq!(canvas(&world, entity).selection(&world).caret(), "MMMM\nx".len());
}

#[test]
fn numeric_input_validates_drafts_steps_and_clamps_through_the_numeric_surface() {
    let doc =
        variant_document(r#"<input id="f" type="number" min="-2" max="10" step="0.5" value="2">"#);
    let (mut world, entity, input) = field_holding(&doc, "");
    assert_eq!(field_text(&world, entity, input), "2");
    tap_keys(&mut world, &[], &["End"]);
    type_key(&mut world, "junk");
    assert_eq!(field_text(&world, entity, input), "2");
    let cursor = world.resource::<acacia_events::EngineEventQueue>().next_cursor();
    tap_keys(&mut world, &[], &["ArrowUp"]);
    assert_eq!(field_text(&world, entity, input), "2.5");
    assert_eq!(change_count(&world, cursor, UIPropertyId::VALUE), 1);
    undo(&mut world);
    assert_eq!(field_text(&world, entity, input), "2");
    redo(&mut world);
    assert_eq!(field_text(&world, entity, input), "2.5");
    tap_keys(&mut world, &[EDIT_ACCELERATOR], &["KeyA"]);
    type_key(&mut world, "99");
    assert_eq!(field_text(&world, entity, input), "99");
    tap_keys(&mut world, &[], &["Enter"]);
    assert_eq!(field_text(&world, entity, input), "10");
    assert_eq!(action_count(&world, cursor, (UIEventId::Submit, UIEventPhase::End)), 1);
    let handle = canvas(&world, entity).identify(input);
    with_canvas_mut(&mut world, entity, |world, state| {
        assert_eq!(
            acacia_ui_mount::set_presentation_number(world, state, handle, -99.0),
            Ok(true)
        );
        assert_eq!(state.direct_text_content(world, input).as_deref(), Some("-2"));
        assert_eq!(acacia_ui_mount::presentation_number(world, state, handle), Ok(-2.0));
    });
}

#[test]
fn search_clears_by_escape_or_its_derived_button_and_undo_restores_text() {
    let doc = variant_document(r#"<input id="f" type="search" command="--search">"#);
    let (mut world, entity, input) = field_holding(&doc, "needle");
    let cursor = world.resource::<acacia_events::EngineEventQueue>().next_cursor();
    tap_keys(&mut world, &[], &["Enter"]);
    assert_eq!(action_count(&world, cursor, (UIEventId::Submit, UIEventPhase::End)), 1);
    tap_keys(&mut world, &[], &["Escape"]);
    assert_eq!(field_text(&world, entity, input), "");
    undo(&mut world);
    assert_eq!(field_text(&world, entity, input), "needle");
    pointer_frame(&mut world, [230.0, 40.0], &["LeftButton"]);
    pointer_frame(&mut world, [230.0, 40.0], &[]);
    assert_eq!(field_text(&world, entity, input), "");
    assert_eq!(change_count(&world, cursor, UIPropertyId::TEXT), 3);
    assert_eq!(action_count(&world, cursor, (UIEventId::Command, UIEventPhase::End)), 0);
}

#[test]
fn escape_cancels_an_authored_field_without_submitting_or_clearing_its_draft() {
    let doc = variant_document(r#"<input id="f" command="--edit">"#);
    let (mut world, entity, input) = field_holding(&doc, "draft");
    let cursor = world.resource::<acacia_events::EngineEventQueue>().next_cursor();
    tap_keys(&mut world, &[], &["Escape"]);
    assert_eq!(field_text(&world, entity, input), "draft");
    assert_eq!(action_count(&world, cursor, (UIEventId::Submit, UIEventPhase::Cancel)), 1);
    assert_eq!(action_count(&world, cursor, (UIEventId::Submit, UIEventPhase::End)), 0);
}

#[test]
fn a_maxlength_stops_a_field_taking_typed_text_at_it() {
    let doc = variant_document(r#"<input id="f" type="text" maxlength="3">"#);
    let (world, entity, input) = field_holding(&doc, "abcdef");
    assert_eq!(field_text(&world, entity, input), "abc");

    let doc = variant_document(r#"<input id="f" type="text" maxlength="-1">"#);
    let (world, entity, input) = field_holding(&doc, "abcdef");
    assert_eq!(
        field_text(&world, entity, input),
        "abcdef",
        "a maxlength that is no count of characters sets no limit"
    );
}
