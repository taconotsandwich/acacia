// -----------------------------------------------------------------------
// Text selection: read and written on an element, replaced by a verb
// -----------------------------------------------------------------------

const SELECTABLE: &str = concat!(
    r#"<!DOCTYPE html><html><body>"#,
    r#"<input id="field" type="text" value="let x"></input>"#,
    r#"<label id="caption">old</label>"#,
    r#"</body></html>"#,
);

#[test]
fn a_text_selection_is_written_and_read_back_through_the_document() {
    let (mut world, canvas) = world(SELECTABLE);

    {
        let doc = document_from_world(&mut world, canvas);
        let field = doc.get_element_by_id("field").unwrap();
        let caption = doc.get_element_by_id("caption").unwrap();

        assert_eq!(field.set_text_selection(5, 1), Ok(true));
        assert_eq!(
            field.text_selection(),
            Some((5, 1)),
            "a selection made leftwards reads back ending before it starts"
        );
        assert_eq!(
            caption.set_text_selection(0, 1),
            Err(UICommandError::PropertyNotWritable)
        );
        assert_eq!(caption.text_selection(), None);
        assert_eq!(field.set_text_selection(0, 9), Err(UICommandError::WrongValueKind));
    }
    frame(&mut world);

    assert_eq!(
        document_from_world(&mut world, canvas)
            .get_element_by_id("field")
            .unwrap()
            .text_selection(),
        Some((5, 1))
    );
}

#[test]
fn replacing_the_selection_types_over_it() {
    let (mut world, canvas) = world(SELECTABLE);

    {
        let doc = document_from_world(&mut world, canvas);
        let field = doc.get_element_by_id("field").unwrap();
        let caption = doc.get_element_by_id("caption").unwrap();

        assert_eq!(field.set_text_selection(1, 5), Ok(true));
        assert_eq!(field.replace_selection("y"), Ok(true));
        assert_eq!(
            caption.replace_selection("y"),
            Err(UICommandError::PropertyNotWritable)
        );
        assert_eq!(field.value(), "ly");
        assert_eq!(
            field.text_selection(),
            Some((2, 2)),
            "the caret lands after what was put in"
        );
    }
    frame(&mut world);

    let doc = document_from_world(&mut world, canvas);
    let field = doc.get_element_by_id("field").unwrap();
    assert_eq!(field.value(), "ly");
    assert_eq!(field.text_selection(), Some((2, 2)));
}

#[test]
fn a_text_selection_splitting_a_multibyte_char_is_refused() {
    let (mut world, canvas) = world(
        r#"<!DOCTYPE html><html><body><input id="field" type="text" value="éx"></input></body></html>"#,
    );

    let field_entity = {
        let doc = document_from_world(&mut world, canvas);
        let field = doc.get_element_by_id("field").unwrap();
        assert_eq!(field.set_text_selection(0, 1), Err(UICommandError::WrongValueKind));
        field.entity()
    };

    let store = world.resource::<UIDocumentStore>();
    let state = store.get(canvas).unwrap();
    let node = state.resolve(&world, field_entity).unwrap();
    assert_eq!(
        state.text_field(&world, node).map(|field| field.selection().range()),
        None,
        "the refused write placed no caret"
    );
}
