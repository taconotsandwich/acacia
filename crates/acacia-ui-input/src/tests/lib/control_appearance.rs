#[test]
fn authored_search_appearance_has_no_invisible_clear_button() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { width: 100%; height: 100%; margin: 0; padding: 0; }
input { appearance: none; width: 150px; height: 24px; }
</style></head><body><input id="search" type="search" value="query"></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let input = node_index(&world, entity, "#search");
    pointer_frame(&mut world, [140.0, 12.0], &["LeftButton"]);
    pointer_frame(&mut world, [140.0, 12.0], &[]);
    assert_eq!(
        canvas(&world, entity).direct_text_content(&world, input).as_deref(),
        Some("query")
    );
    assert_eq!(canvas(&world, entity).focused_node, Some(input));
    key_frame(&mut world, [140.0, 12.0], &["Escape"]);
    assert_eq!(
        canvas(&world, entity).direct_text_content(&world, input).as_deref(),
        Some("")
    );
}
