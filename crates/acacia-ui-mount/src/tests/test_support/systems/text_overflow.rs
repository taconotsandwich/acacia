/// Lay out one 60px-wide non-wrapping `div` carrying `text` under
/// `text-overflow`, next to a second `div` carrying nothing but an ellipsis, and
/// return both shapes: the second one names the glyph the first is cut with.
pub fn shape_overflowing(text_overflow: &str, text: &str) -> (ShapedText, ShapedText) {
    let html = format!(
        concat!(
            "<style>",
            "html, body {{ display: flex; width: 100%; height: 100%; margin: 0; }}",
            "body {{ flex-direction: column; }}",
            "div {{ display: block; font-size: 16px; line-height: 20px; }}",
            "#t {{ width: 60px; overflow: hidden; white-space: nowrap; text-overflow: {}; }}",
            "</style>",
            "<div id=\"t\">{}</div><div id=\"e\">\u{2026}</div>"
        ),
        text_overflow, text
    );
    let (world, entity) = input_canvas(&html, 640, 320);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    let shape_of = |selector: &str| {
        let element = node_index(&world, entity, selector);
        let text_node = world.get::<acacia_ecs::Children>(element).unwrap().0[0];
        state
            .shaped_text(&world, text_node)
            .unwrap_or_else(|| panic!("{selector} should be shaped"))
            .clone()
    };
    (shape_of("#t"), shape_of("#e"))
}

pub fn ellipsis_id(shape: &ShapedText) -> u16 {
    shape.lines[0].glyphs[0].glyph_id
}
