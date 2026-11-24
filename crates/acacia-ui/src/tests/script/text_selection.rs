// -----------------------------------------------------------------------
// Text selection: read and written by its identifier, typed over by a verb
// -----------------------------------------------------------------------

const SELECTABLE: &str = concat!(
    r#"<html><body>"#,
    r#"<input id="field" type="text" value="let x"></input>"#,
    r#"<label id="caption">old</label>"#,
    r#"</body></html>"#,
);

/// The value a field holds, read straight from the mounted document.
fn field_value(world: &World, canvas: Entity, field: UiElementId) -> String {
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(canvas).unwrap();
    let node = state.resolve(field).unwrap();
    state.direct_text_content(node).unwrap_or_default()
}

#[test]
fn a_text_selection_is_written_and_read_back_by_its_identifier() {
    let (mut world, canvas) = world(SELECTABLE);
    let field = element(&world, canvas, "field");
    let caption = element(&world, canvas, "caption");

    let (written, read, off_field, past_end) = queue(&mut world, |commands| {
        (
            commands.set_text_selection(field, 5, 1),
            commands.get(field, UiPropertyId::TEXT_SELECTION),
            commands.set_text_selection(caption, 0, 1),
            commands.set_text_selection(field, 0, 9),
        )
    });
    frame(&mut world);

    served(&world, written);
    assert_eq!(
        served_property(&world, read),
        UiPropertyValueData::Range(acacia_ui_api::UiRange {
            start: 5,
            end: 1,
            class: acacia_ui_api::UiStringRef::EMPTY,
        }),
        "a selection made leftwards reads back ending before it starts"
    );
    assert_eq!(
        refused(&world, off_field),
        UiCommandError::PropertyNotWritable
    );
    assert_eq!(refused(&world, past_end), UiCommandError::WrongValueKind);
}

#[test]
fn replacing_the_selection_types_over_it() {
    let (mut world, canvas) = world(SELECTABLE);
    let field = element(&world, canvas, "field");
    let caption = element(&world, canvas, "caption");

    let (replaced, off_field, caret) = queue(&mut world, |commands| {
        commands.set_text_selection(field, 1, 5);
        (
            commands.try_replace_selection(field, "y"),
            commands.try_replace_selection(caption, "y"),
            commands.get(field, UiPropertyId::TEXT_SELECTION),
        )
    });
    frame(&mut world);

    served(&world, replaced);
    assert_eq!(field_value(&world, canvas, field), "ly");
    assert_eq!(
        served_property(&world, caret),
        UiPropertyValueData::Range(acacia_ui_api::UiRange {
            start: 2,
            end: 2,
            class: acacia_ui_api::UiStringRef::EMPTY,
        }),
        "the caret lands after what was put in"
    );
    assert_eq!(
        refused(&world, off_field),
        UiCommandError::PropertyNotWritable
    );
}

/// A selection draws in the selection's own style, so a range that names a
/// class is not a selection.
#[test]
fn a_text_selection_naming_a_class_is_refused() {
    let (world, canvas) = world(SELECTABLE);
    let field = element(&world, canvas, "field");
    let write = batch(|writer| {
        let class = writer.push_str("kw").unwrap();
        vec![acacia_ui_api::UiPresentationCommandData::TrySet(
            acacia_ui_api::UiCommandTargetValue {
                command: UiCommandId::new(1),
                element: field,
                property: UiPropertyId::TEXT_SELECTION,
                value: UiPropertyValue::new(UiPropertyValueData::Range(acacia_ui_api::UiRange {
                    start: 0,
                    end: 1,
                    class,
                })),
            },
        )]
    });
    let answer = crate::execute_presentation_message(&world, &write).expect("the batch decodes");
    let message = acacia_ui_api::UiMessage::parse(&answer).expect("the answer is a message");
    let root: acacia_ui_api::UiDirectResult = message.root().expect("a direct result");
    let result = message.element(root.results, 0).expect("one result");
    assert_eq!(result.error.get(), Some(UiCommandError::WrongValueKind));
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(canvas).unwrap();
    let node = state.resolve(field).unwrap();
    assert_eq!(
        state.text_field(node).map(|field| field.selection().range()),
        None,
        "the refused write placed no caret"
    );
}
