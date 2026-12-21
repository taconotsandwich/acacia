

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
    let store = world.resource::<UIDocumentStore>();
    let state = store
        .get(entity)
        .expect("the canvas should hold a document");

    let views = UIWorldViews::new(&world);
    let view = views.tree(state);
    let children = view.children(element);
    let upright = raster_keys(&world, state, children[0]);
    let slanted = raster_keys(&world, state, view.children(children[1])[0]);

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
    let store = world.resource::<UIDocumentStore>();
    let state = store
        .get(entity)
        .expect("the canvas should hold a document");

    let views = UIWorldViews::new(&world);
    let view = views.tree(state);
    let mut keys = Vec::new();
    for selector in ["#a", "#b"] {
        let element = node_index(&world, entity, selector);
        let text_node = view.children(element)[0];
        keys.push(
            state
                .shaped_text_key(&world, text_node)
                .unwrap_or_else(|| panic!("{selector} should have a shape key"))
                .clone(),
        );
    }
    assert_eq!(keys[0].text, keys[1].text);
    assert_eq!(keys[0].font_style, acacia_text::FontStyle::Normal);
    assert_eq!(keys[1].font_style, acacia_text::FontStyle::Italic);
    assert_ne!(keys[0], keys[1]);
}
