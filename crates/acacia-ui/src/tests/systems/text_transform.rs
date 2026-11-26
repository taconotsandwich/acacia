// What an authored `text-transform` does: which text is shaped, and what has to
// reshape when the case changes.

/// Lay out one `div` carrying `text` under `css` and return the shape of its
/// first text node.
fn shaped_case(css: &str, text: &str) -> ShapedText {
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
    let store = world.resource::<UiDocumentStore>();
    let state = store
        .get(entity)
        .expect("the canvas should hold a document");
    let text_node = state.dom().node(element).children[0];
    state
        .shaped_text
        .get(&text_node)
        .expect("the text should be shaped")
        .clone()
}

/// The glyphs a shape draws, which say what text was actually handed to the
/// shaper without depending on the font it was shaped in.
fn glyphs_of(shape: &ShapedText) -> Vec<u16> {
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
#[test]
pub(super) fn an_authored_transform_decides_the_text_that_is_shaped() {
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

/// A transform that changes length still leaves every shaped cluster
/// addressing the text the author wrote.
#[test]
fn a_transform_that_changes_length_still_reports_source_positions() {
    let shape = shaped_case("text-transform: uppercase;", "a\u{00df}b");
    let sources: Vec<(usize, usize)> = shape.lines[0]
        .glyphs
        .iter()
        .map(|glyph| (glyph.source_start, glyph.source_end))
        .collect();
    // Four shaped glyphs from three authored characters, and the two letters
    // the sharp s became both stand for the two bytes it occupies.
    assert_eq!(sources, [(0, 1), (1, 3), (1, 3), (3, 4)]);
}

/// The measure key records the case, because two nodes with the same authored
/// text under different transforms do not shape to the same thing.
#[test]
fn the_measure_key_records_the_case() {
    let html = concat!(
        "<style>",
        "html, body { display: flex; width: 100%; height: 100%; margin: 0; }",
        "body { flex-direction: column; }",
        "div { display: flex; width: 320px; font-size: 16px; line-height: 20px; }",
        "#b { text-transform: uppercase; }",
        "</style>",
        "<div id=\"a\">handgloves</div><div id=\"b\">handgloves</div>"
    );
    let (world, entity) = input_canvas(html, 640, 320);
    let store = world.resource::<UiDocumentStore>();
    let state = store
        .get(entity)
        .expect("the canvas should hold a document");

    let mut keys = Vec::new();
    for selector in ["#a", "#b"] {
        let element = node_index(&world, entity, selector);
        let text_node = state.dom().node(element).children[0];
        keys.push(
            state
                .shaped_text_keys
                .get(&text_node)
                .unwrap_or_else(|| panic!("{selector} should have a shape key"))
                .clone(),
        );
    }
    assert_eq!(keys[0].text, keys[1].text);
    assert_eq!(keys[0].text_transform, acacia_ui_style::TextTransform::None);
    assert_eq!(
        keys[1].text_transform,
        acacia_ui_style::TextTransform::Uppercase
    );
    assert_ne!(keys[0], keys[1]);
}
