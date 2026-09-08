// What an authored `font-style` does: which face the text is set in, and what
// has to reshape when the slant changes.

/// The atlas key of every glyph of `node`, which names the bitmap the glyph is
/// rasterized into and so says which face it was set in.
fn raster_keys(state: &MountedUiInstance, node: u32) -> Vec<acacia_ui_text::GlyphKey> {
    state
        .shaped_text
        .get(&node)
        .expect("the text should be shaped")
        .lines
        .iter()
        .flat_map(|line| line.glyphs.iter())
        .map(|glyph| glyph.raster_keys(1.0).0)
        .collect()
}

/// The atlas keys of one `div` carrying `Handgloves` under `css`.
fn keys_under(css: &str) -> Vec<acacia_ui_text::GlyphKey> {
    let html = format!(
        concat!(
            "<style>",
            "html, body {{ display: flex; width: 100%; height: 100%; margin: 0; }}",
            "body {{ flex-direction: column; }}",
            "div {{ display: flex; font-size: 16px; line-height: 20px; {} }}",
            "</style>",
            "<div id=\"t\">Handgloves</div>"
        ),
        css
    );
    let (world, entity) = input_canvas(&html, 640, 320);
    let element = node_index(&world, entity, "#t");
    let store = world.resource::<UiDocumentStore>();
    let state = store
        .get(entity)
        .expect("the canvas should hold a document");
    raster_keys(state, state.dom().node(element).children[0])
}

/// Whether two runs draw the same glyphs of the same face at the same size out
/// of different bitmaps, which is what a slant the family cannot draw does.
fn same_glyphs_apart(a: &[acacia_ui_text::GlyphKey], b: &[acacia_ui_text::GlyphKey]) -> bool {
    a.len() == b.len()
        && !a.is_empty()
        && a.iter().zip(b).all(|(a, b)| {
            a.font_id == b.font_id
                && a.glyph_id == b.glyph_id
                && a.raster_size_tenths == b.raster_size_tenths
                && a != b
        })
}

/// An authored slant reaches the shaper as a font attribute. The test font is
/// a single upright face, so the slant is synthesized from it: the same glyphs
/// of the same face come out as different bitmaps, which is what says the
/// attribute arrived.
#[test]
fn an_authored_slant_selects_the_face_the_text_is_set_in() {
    let upright = keys_under("");
    assert_eq!(keys_under("font-style: normal;"), upright);

    for css in ["font-style: italic;", "font-style: oblique;"] {
        assert!(
            same_glyphs_apart(&keys_under(css), &upright),
            "{css} should reach the shaper"
        );
    }
}

/// A span states its own slant inside a paragraph it does not lay out, so the
/// run it contributes is set in its own face while its neighbours keep theirs.
#[test]
fn a_span_is_set_in_its_own_slant_inside_a_shared_paragraph() {
    let html = concat!(
        "<style>",
        "html, body { display: flex; width: 100%; height: 100%; margin: 0; }",
        "body { flex-direction: column; }",
        "div { display: flex; width: 320px; font-size: 16px; line-height: 20px; }",
        "span { font-style: italic; }",
        "</style>",
        "<div id=\"t\">aa<span>aa</span></div>"
    );
    let (world, entity) = input_canvas(html, 640, 320);
    let element = node_index(&world, entity, "#t");
    let store = world.resource::<UiDocumentStore>();
    let state = store
        .get(entity)
        .expect("the canvas should hold a document");

    let paragraph = state.dom().node(element);
    let upright = raster_keys(state, paragraph.children[0]);
    let slanted = raster_keys(state, state.dom().node(paragraph.children[1]).children[0]);

    assert!(same_glyphs_apart(&slanted, &upright));
}

/// The measure key records the slant, because two nodes with the same authored
/// text under different slants are not set in the same face and do not measure
/// the same.
#[test]
fn the_measure_key_records_the_slant() {
    let html = concat!(
        "<style>",
        "html, body { display: flex; width: 100%; height: 100%; margin: 0; }",
        "body { flex-direction: column; }",
        "div { display: flex; width: 320px; font-size: 16px; line-height: 20px; }",
        "#b { font-style: italic; }",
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
    assert_eq!(keys[0].font_style, acacia_ui_text::FontStyle::Normal);
    assert_eq!(keys[1].font_style, acacia_ui_text::FontStyle::Italic);
    assert_ne!(keys[0], keys[1]);
}
