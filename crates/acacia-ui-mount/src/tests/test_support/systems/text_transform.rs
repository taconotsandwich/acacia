// What an authored `text-transform` does: which text is shaped, and what has to
// reshape when the case changes.

/// Lay out one `div` carrying `text` under `css` and return the shape of its
/// first text node.
pub fn shaped_case(css: &str, text: &str) -> ShapedText {
    let html = format!(
        concat!(
            "<style>",
            "html, body {{ display: flex; width: 100%; height: 100%; margin: 0; }}",
            "body {{ flex-direction: column; }}",
            "div {{ display: flex; font-size: 16px; line-height: 20px; {} }}",
            "</style>",
            "<div id=\"t\">{}</div>"
        ),
        css, text
    );
    let (world, entity) = input_canvas(&html, 640, 320);
    let element = node_index(&world, entity, "#t");
    let store = world.resource::<UIDocumentStore>();
    let state = store
        .get(entity)
        .expect("the canvas should hold a document");
    let text_node = world.get::<acacia_ecs::Children>(element).unwrap().0[0];
    state
        .shaped_text(&world, text_node)
        .expect("the text should be shaped")
        .clone()
}

/// The glyphs a shape draws, which say what text was actually handed to the
/// shaper without depending on the font it was shaped in.
pub fn glyphs_of(shape: &ShapedText) -> Vec<u16> {
    shape
        .lines
        .iter()
        .flat_map(|line| line.glyphs.iter())
        .map(|glyph| glyph.glyph_id)
        .collect()
}

/// An authored transform reaches preparation: the glyphs shaped are the ones
/// the transformed text asks for, which are the ones the same text authored in
/// that case would have shaped to on its own.
pub fn an_authored_transform_decides_the_text_that_is_shaped() {
    for (css, authored, same_as) in [
        ("text-transform: uppercase;", "Handgloves", "HANDGLOVES"),
        ("text-transform: lowercase;", "Handgloves", "handgloves"),
        ("text-transform: capitalize;", "hand gloves", "Hand Gloves"),
        ("text-transform: none;", "Handgloves", "Handgloves"),
    ] {
        assert_eq!(
            glyphs_of(&shaped_case(css, authored)),
            glyphs_of(&shaped_case("", same_as)),
            "{css} on {authored}"
        );
    }
    // And the transform is doing something: an upper cased text does not shape
    // to what its source spells.
    assert_ne!(
        glyphs_of(&shaped_case("text-transform: uppercase;", "Handgloves")),
        glyphs_of(&shaped_case("", "Handgloves"))
    );
}
