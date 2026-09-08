/// Lay out one 60px-wide non-wrapping `div` carrying `text` under
/// `text-overflow`, next to a second `div` carrying nothing but an ellipsis, and
/// return both shapes: the second one names the glyph the first is cut with.
fn shape_overflowing(text_overflow: &str, text: &str) -> (ShapedText, ShapedText) {
    let html = format!(
        concat!(
            "<style>",
            "html, body {{ display: flex; width: 100%; height: 100%; margin: 0; }}",
            "body {{ flex-direction: column; }}",
            "div {{ display: flex; font-size: 16px; line-height: 20px; }}",
            "#t {{ width: 60px; white-space: nowrap; text-overflow: {}; }}",
            "</style>",
            "<div id=\"t\">{}</div><div id=\"e\">\u{2026}</div>"
        ),
        text_overflow, text
    );
    let (world, entity) = input_canvas(&html, 640, 320);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();
    let shape_of = |selector: &str| {
        let element = node_index(&world, entity, selector);
        let text_node = state.dom().node(element).children[0];
        state
            .shaped_text
            .get(&text_node)
            .unwrap_or_else(|| panic!("{selector} should be shaped"))
            .clone()
    };
    (shape_of("#t"), shape_of("#e"))
}

fn ellipsis_id(shape: &ShapedText) -> u16 {
    shape.lines[0].glyphs[0].glyph_id
}

#[test]
fn ellipsis_cuts_an_overflowing_line_down_to_the_box() {
    let (elided, ellipsis) = shape_overflowing("ellipsis", "aaaaaaaaaaaaaaaaaaaa");

    let line = &elided.lines[0];
    assert_eq!(
        line.glyphs.last().expect("the line keeps glyphs").glyph_id,
        ellipsis_id(&ellipsis),
        "the authored ellipsis should end the cut line"
    );
    assert!(
        line_width(line) <= 60.0 + 0.01,
        "the cut line should fit the 60px box, occupies {}",
        line_width(line)
    );
}

/// `clip` is the initial value, so an undeclared box and a `clip` box both keep
/// every cluster and overflow.
#[test]
fn clip_keeps_the_clusters_that_do_not_fit() {
    let text = "aaaaaaaaaaaaaaaaaaaa";
    let (clipped, ellipsis) = shape_overflowing("clip", text);

    assert_eq!(clipped.lines[0].glyphs.len(), text.len());
    assert!(
        line_width(&clipped.lines[0]) > 60.0,
        "clipped text should still overflow its box"
    );
    assert!(
        !clipped.lines[0]
            .glyphs
            .iter()
            .any(|glyph| glyph.glyph_id == ellipsis_id(&ellipsis)),
        "nothing should be cut under `clip`"
    );
}

/// The cut is applied to the shape stored for paint, so two boxes that differ
/// only in `text-overflow` cannot share a measure-cache entry.
#[test]
fn the_measure_key_records_the_elision() {
    let html = concat!(
        "<style>",
        "html, body { display: flex; width: 100%; height: 100%; margin: 0; }",
        "body { flex-direction: column; }",
        "div { display: flex; width: 60px; font-size: 16px; line-height: 20px; ",
        "white-space: nowrap; }",
        "#b { text-overflow: ellipsis; }",
        "</style>",
        "<div id=\"a\">aaaaaaaaaaaaaaaaaaaa</div><div id=\"b\">aaaaaaaaaaaaaaaaaaaa</div>"
    );
    let (world, entity) = input_canvas(html, 640, 320);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();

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
    assert_eq!(keys[0].elide_bucket, None);
    assert_eq!(keys[1].elide_bucket, Some(60));
}

/// The property belongs to the block container, not to the text: an inline span
/// inside an elided box is cut with the box, and its own shape ends with the
/// ellipsis when the box edge falls in it.
#[test]
fn an_inline_span_is_cut_with_the_box_it_flows_in() {
    let html = concat!(
        "<style>",
        "html, body { display: flex; width: 100%; height: 100%; margin: 0; }",
        "body { flex-direction: column; }",
        "div { display: flex; width: 60px; font-size: 16px; line-height: 20px; ",
        "white-space: nowrap; text-overflow: ellipsis; }",
        "</style>",
        "<div id=\"t\">aa<span id=\"s\">bbbbbbbbbbbbbbbb</span></div>"
    );
    let (world, entity) = input_canvas(html, 640, 320);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();

    let span = node_index(&world, entity, "#s");
    let span_text = state.dom().node(span).children[0];
    let shape = state
        .shaped_text
        .get(&span_text)
        .expect("the span should be shaped");
    let last = shape.lines[0]
        .glyphs
        .last()
        .expect("the span keeps glyphs on the line");
    assert!(
        shape.lines[0].glyphs.len() < "bbbbbbbbbbbbbbbb".len(),
        "the span should lose the clusters past the box"
    );
    assert_eq!(
        last.source_end,
        "bbbbbbbbbbbbbbbb".len(),
        "the ellipsis should stand for the span's own elided source"
    );
    assert!(
        line_width(&shape.lines[0]) <= 60.0 + 0.01,
        "the span's own line should end inside the box"
    );
}
