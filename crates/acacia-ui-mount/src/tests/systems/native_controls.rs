

#[test]
fn visibility_hidden_element_is_not_hit_testable() {
    let base = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#a { width: 100px; height: 100px; __VIS__ }
</style></head><body><div id="a"></div></body></html>"#;

    // Visible: a point over #a hits #a.
    let visible = base.replace("__VIS__", "");
    let (world, entity) = input_canvas(&visible, 200, 200);
    let a = node_index(&world, entity, "#a");
    assert_eq!(
        hit_test_canvas_at(&canvas(&world, entity), [10.0, 10.0]),
        Some(a),
        "a visible element should be hit"
    );

    // Hidden: the same point no longer hits #a; it falls through to an
    // ancestor, matching CSS `visibility: hidden` non-interactivity.
    let hidden = base.replace("__VIS__", "visibility: hidden;");
    let (world, entity) = input_canvas(&hidden, 200, 200);
    let a = node_index(&world, entity, "#a");
    assert_ne!(
        hit_test_canvas_at(&canvas(&world, entity), [10.0, 10.0]),
        Some(a),
        "a visibility:hidden element must not be hit"
    );
}
