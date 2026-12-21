

/// An authored transform reaches preparation: the glyphs shaped are the ones
/// the transformed text asks for, which are the ones the same text authored in
/// that case would have shaped to on its own.
#[test]
pub(super) fn an_authored_transform_decides_the_text_that_is_shaped() {
    crate::test_support::systems::an_authored_transform_decides_the_text_that_is_shaped();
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
    let store = world.resource::<UIDocumentStore>();
    let state = store
        .get(entity)
        .expect("the canvas should hold a document");

    let views = UIWorldViews::new(&world);
    let tree = views.tree(state);
    let mut keys = Vec::new();
    for selector in ["#a", "#b"] {
        let element = node_index(&world, entity, selector);
        let text_node = tree.children(element)[0];
        keys.push(
            state
                .shaped_text_key(&world, text_node)
                .unwrap_or_else(|| panic!("{selector} should have a shape key"))
                .clone(),
        );
    }
    assert_eq!(keys[0].text, keys[1].text);
    assert_eq!(keys[0].text_transform, acacia_text::TextTransform::None);
    assert_eq!(
        keys[1].text_transform,
        acacia_text::TextTransform::Uppercase
    );
    assert_ne!(keys[0], keys[1]);
}

/// The content language reaches preparation: Turkish content upper cases `i`
/// to the dotted capital, the same letter in English to a plain `I`, and the
/// measure key records the language each text was shaped in.
#[test]
fn the_content_language_tailors_the_case_that_is_shaped() {
    let html = concat!(
        "<style>",
        "html, body { display: flex; width: 100%; height: 100%; margin: 0; }",
        "body { flex-direction: column; }",
        "div { display: flex; width: 320px; font-size: 16px; line-height: 20px; text-transform: uppercase; }",
        "</style>",
        "<div id=\"tr\" lang=\"tr\">i</div><div id=\"en\" lang=\"en\">i</div><div id=\"dotted\">\u{0130}</div>"
    );
    let (world, entity) = input_canvas(html, 640, 320);
    let store = world.resource::<UIDocumentStore>();
    let state = store
        .get(entity)
        .expect("the canvas should hold a document");

    let views = UIWorldViews::new(&world);
    let tree = views.tree(state);
    let mut languages = Vec::new();
    let mut glyphs = Vec::new();
    for selector in ["#tr", "#en", "#dotted"] {
        let element = node_index(&world, entity, selector);
        let text_node = tree.children(element)[0];
        let key = state
            .shaped_text_key(&world, text_node)
            .unwrap_or_else(|| panic!("{selector} should have a shape key"));
        languages.push(key.language.clone());
        let shape = state
            .shaped_text(&world, text_node)
            .unwrap_or_else(|| panic!("{selector} should be shaped"));
        glyphs.push(shape.lines[0].glyphs[0].glyph_id);
    }
    assert_eq!(languages[0].as_deref(), Some("tr"));
    assert_eq!(languages[1].as_deref(), Some("en"));
    assert_eq!(languages[2], None);
    assert_eq!(glyphs[0], glyphs[2], "Turkish i upper cases to the dotted capital");
    assert_ne!(glyphs[0], glyphs[1], "English i upper cases to a plain I");
}
