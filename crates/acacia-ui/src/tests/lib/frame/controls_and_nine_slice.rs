/// `<input>` is an empty element, so a field's value is never a text child a
/// parent paints for it: the field derives its own display text. This is what
/// proves the value it holds reaches the glyphs.
#[test]
fn native_text_input_paints_the_value_it_holds() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 200px; height: 28px; }
</style></head><body><input id="f"></input></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 300, 100);
    let f = node_index(&world, entity, "#f");
    pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
    placeholder_frame(&mut world);
    assert!(
        node_glyphs(&world, entity, f).is_empty(),
        "an empty field with no hint authored paints no text"
    );

    type_frame(&mut world, [20.0, 14.0], "Ada");
    placeholder_frame(&mut world);
    {
        let state = canvas(&world, entity);
        let views = acacia_ui_mount::UIWorldViews::new(&world);
        assert_eq!(state.direct_text_content(&world, f).as_deref(), Some("Ada"));
        assert!(
            views.tree(&state).direct_text_nodes(f).next().is_none(),
            "the value is displayed, never added to the document"
        );
    }
    assert_eq!(derived_text(&world, entity, f).as_deref(), Some("Ada"));
    assert!(
        !node_glyphs(&world, entity, f).is_empty(),
        "a field paints the value it holds"
    );

    key_frame(&mut world, [20.0, 14.0], &["Backspace"]);
    key_frame(&mut world, [20.0, 14.0], &[]);
    key_frame(&mut world, [20.0, 14.0], &["Backspace"]);
    key_frame(&mut world, [20.0, 14.0], &[]);
    key_frame(&mut world, [20.0, 14.0], &["Backspace"]);
    placeholder_frame(&mut world);
    assert_eq!(
        canvas(&world, entity).direct_text_content(&world, f).as_deref(),
        Some("")
    );
    assert!(
        node_glyphs(&world, entity, f).is_empty(),
        "emptying the field paints no text again"
    );
}
