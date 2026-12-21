/// Lay out one `width`-wide `div` carrying `text` under `letter-spacing` and
/// return the shape of its text child.
pub fn shape_tracked(letter_spacing: &str, text: &str, width: u32) -> ShapedText {
    let html = format!(
        concat!(
            "<style>",
            "html, body {{ display: flex; width: 100%; height: 100%; margin: 0; }}",
            "body {{ flex-direction: column; }}",
            "#t {{ display: flex; width: {}px; font-size: 16px; line-height: 20px; ",
            "letter-spacing: {}; }}",
            "</style>",
            "<div id=\"t\">{}</div>"
        ),
        width, letter_spacing, text
    );
    let (world, entity) = input_canvas(&html, 640, 320);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    let element = node_index(&world, entity, "#t");
    let text_node = world.get::<acacia_ecs::Children>(element).unwrap().0[0];
    state
        .shaped_text(&world, text_node)
        .unwrap_or_else(|| panic!("letter-spacing: {letter_spacing} text should be shaped"))
        .clone()
}
