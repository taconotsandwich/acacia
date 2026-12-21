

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
        "div { display: block; width: 60px; font-size: 16px; line-height: 20px; ",
        "overflow: hidden; white-space: nowrap; }",
        "#b { text-overflow: ellipsis; }",
        "</style>",
        "<div id=\"a\">aaaaaaaaaaaaaaaaaaaa</div><div id=\"b\">aaaaaaaaaaaaaaaaaaaa</div>"
    );
    let (world, entity) = input_canvas(html, 640, 320);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();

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
        "div { display: block; width: 60px; font-size: 16px; line-height: 20px; ",
        "overflow: hidden; white-space: nowrap; text-overflow: ellipsis; }",
        "</style>",
        "<div id=\"t\">aa<span id=\"s\">bbbbbbbbbbbbbbbb</span></div>"
    );
    let (world, entity) = input_canvas(html, 640, 320);
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();

    let span = node_index(&world, entity, "#s");
    let views = UIWorldViews::new(&world);
    let span_text = views.tree(state).children(span)[0];
    let shape = state
        .shaped_text(&world, span_text)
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

#[test]
fn text_overflow_ellipsis_does_not_elide_when_overflow_is_visible() {
    let html = concat!(
        "<style>",
        "html, body { display: flex; width: 100%; height: 100%; margin: 0; }",
        "body { flex-direction: column; }",
        "div { display: block; width: 60px; font-size: 16px; line-height: 20px; ",
        "white-space: nowrap; text-overflow: ellipsis; overflow: visible; }",
        "</style>",
        "<div id=\"t\">aaaaaaaaaaaaaaaaaaaa</div><div id=\"e\">\u{2026}</div>"
    );
    let (world, entity) = input_canvas(html, 640, 320);
    let target = node_index(&world, entity, "#t");
    let e = node_index(&world, entity, "#e");
    let store = world.resource::<UIDocumentStore>();
    let state = store.get(entity).unwrap();
    let views = UIWorldViews::new(&world);
    let tree = views.tree(state);
    let text = tree.children(target)[0];
    let shape = tree.shaped_text(text).unwrap();
    let e_shape = tree.shaped_text(tree.children(e)[0]).unwrap();
    let eid = ellipsis_id(e_shape);
    assert_eq!(shape.lines[0].glyphs.len(), "aaaaaaaaaaaaaaaaaaaa".len());
    assert!(!shape.lines[0].glyphs.iter().any(|g| g.glyph_id == eid));
}
