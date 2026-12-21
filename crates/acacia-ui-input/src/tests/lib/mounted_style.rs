// -----------------------------------------------------------------------
// Runtime style overrides in the cascade a mount resolves
// -----------------------------------------------------------------------

/// Typing is a write to the mount. The document the canvas mounted is what a
/// second canvas would mount, and it still says what the author wrote.
#[test]
fn typing_into_an_input_writes_the_mount_and_not_the_document() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 240px; height: 28px; }
</style></head><body><input id="f"></input></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 300, 100);
    let input = node_index(&world, entity, "#f");
    let document = canvas(&world, entity).document.clone();
    let node_count = acacia_ui_mount::test_support::fixture_dom(&document).nodes.len();

    pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
    type_frame(&mut world, [20.0, 14.0], "typed");

    let state = canvas(&world, entity);
    assert_eq!(state.direct_text_content(&world, input).as_deref(), Some("typed"));
    let doc_dom = acacia_ui_mount::test_support::fixture_dom(&document);
    let doc_input = doc_dom.query_selector("#f").unwrap();
    assert_eq!(
        doc_dom.direct_text_content(doc_input),
        None,
        "the shared document is never typed into"
    );
    assert_eq!(
        doc_dom.nodes.len(),
        node_count,
        "and typing adds no node to it"
    );
    assert_eq!(
        state.selection(&world).caret(),
        "typed".len(),
        "the caret is the mount's own"
    );
}
