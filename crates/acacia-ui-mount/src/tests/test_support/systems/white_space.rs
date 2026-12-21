/// The advance width a shaped line occupies, which `ShapedText::width` does not
/// report for inline-managed text (inline layout overwrites it with the node's
/// box width).
pub fn line_width(line: &acacia_text::ShapedLine) -> f32 {
    line.glyphs
        .iter()
        .map(|glyph| glyph.layout_x + glyph.advance_width)
        .fold(0.0, f32::max)
}

/// Lay out one `320px`-wide `div` carrying `text` under `white_space` and return
/// the shape of its text child.
pub fn shape_under(white_space: &str, text: &str) -> ShapedText {
    let html = format!(
        concat!(
            "<style>",
            "html, body {{ display: flex; width: 100%; height: 100%; margin: 0; }}",
            "body {{ flex-direction: column; }}",
            "#t {{ display: flex; width: 320px; font-size: 16px; line-height: 20px; ",
            "white-space: {}; }}",
            "</style>",
            "<div id=\"t\">{}</div>"
        ),
        white_space, text
    );
    let (world, entity) = input_canvas(&html, 640, 320);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    let element = node_index(&world, entity, "#t");
    let text_node = world.get::<acacia_ecs::Children>(element).unwrap().0[0];
    state
        .shaped_text(&world, text_node)
        .unwrap_or_else(|| panic!("{white_space} text should be shaped"))
        .clone()
}
