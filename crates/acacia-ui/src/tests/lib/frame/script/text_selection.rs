// -----------------------------------------------------------------------
// Text selection: read and written by its identifier, typed over by a verb
// -----------------------------------------------------------------------

const SELECTABLE: &str = concat!(
    r#"<!DOCTYPE html><html><body>"#,
    r#"<input id="field" type="text" value="let x"></input>"#,
    r#"<label id="caption">old</label>"#,
    r#"</body></html>"#,
);

/// The value a field holds, read straight from the mounted document.
fn field_value(world: &World, canvas: Entity, field: Entity) -> String {
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    let node = state.resolve(world, field).unwrap();
    state.direct_text_content(world, node).unwrap_or_default()
}

#[test]
fn a_text_selection_is_written_and_read_back_by_its_identifier() {
    let (mut world, canvas) = world(SELECTABLE);
    let field = element(&world, canvas, "field");
    let caption = element(&world, canvas, "caption");

    let (written, read, off_field, past_end) = queue(&mut world, |commands| {
        (
            commands.set_text_selection(field, 5, 1),
            commands.get_text_selection(field),
            commands.set_text_selection(caption, 0, 1),
            commands.set_text_selection(field, 0, 9),
        )
    });
    frame(&mut world);

    served(&world, written);
    assert_eq!(
        served_property(&world, read),
        UIPropertyValueData::Range(acacia_ui_api::UITextRange {
            start: 5,
            end: 1,
            class: acacia_ui_api::UIStringRef::EMPTY,
        }),
        "a selection made leftwards reads back ending before it starts"
    );
    assert_eq!(
        refused(&world, off_field),
        UICommandError::PropertyNotWritable
    );
    assert_eq!(refused(&world, past_end), UICommandError::WrongValueKind);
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
            commands.get_text_selection(field),
        )
    });
    frame(&mut world);

    served(&world, replaced);
    assert_eq!(field_value(&world, canvas, field), "ly");
    assert_eq!(
        served_property(&world, caret),
        UIPropertyValueData::Range(acacia_ui_api::UITextRange {
            start: 2,
            end: 2,
            class: acacia_ui_api::UIStringRef::EMPTY,
        }),
        "the caret lands after what was put in"
    );
    assert_eq!(
        refused(&world, off_field),
        UICommandError::PropertyNotWritable
    );
}

/// A selection draws in the selection's own style, so a range that names a
/// class is not a selection.
#[test]
fn a_text_selection_naming_a_class_is_refused() {
    let (mut world, canvas) = world(SELECTABLE);
    let field = element(&world, canvas, "field");
    let write = batch(|writer| {
        let class = writer.push_str("kw").unwrap();
        vec![acacia_ui_api::UIPresentationCommandData::WriteControlProperty(
            acacia_ui_api::UICommandTargetValue {
                command: UICommandId::new(1),
                element: entity_to_u64(field),
                property: UIPropertyId::TEXT_SELECTION,
                value: UIPropertyValue::new(UIPropertyValueData::Range(acacia_ui_api::UITextRange {
                    start: 0,
                    end: 1,
                    class,
                })),
            },
        )]
    });
    let answer = crate::execute_presentation_message(&mut world, &write, &mut |_| None).expect("the batch decodes");
    let message = acacia_ui_api::UIMessage::parse(&answer).expect("the answer is a message");
    let root: acacia_ui_api::UIDirectResult = message.root().expect("a direct result");
    let result = message.element(root.results, 0).expect("one result");
    assert_eq!(result.error.get(), Some(UICommandError::WrongValueKind));
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    let node = state.resolve(&world, field).unwrap();
    assert_eq!(
        state.text_field(&world, node).map(|field| field.selection().range()),
        None,
        "the refused write placed no caret"
    );
}
