/// Lay out one `width`-wide `div` carrying `text` under `letter-spacing` and
/// return the shape of its text child.
fn shape_tracked(letter_spacing: &str, text: &str, width: u32) -> ShapedText {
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
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();
    let element = node_index(&world, entity, "#t");
    let text_node = state.dom().node(element).children[0];
    state
        .shaped_text
        .get(&text_node)
        .unwrap_or_else(|| panic!("letter-spacing: {letter_spacing} text should be shaped"))
        .clone()
}

#[test]
fn tracking_widens_the_line_by_one_gap_per_cluster() {
    let plain = shape_tracked("normal", "abcd", 320);
    let tracked = shape_tracked("4px", "abcd", 320);
    assert_eq!(plain.lines[0].glyphs.len(), 4);
    assert_eq!(tracked.lines[0].glyphs.len(), 4);

    let widened = line_width(&tracked.lines[0]) - line_width(&plain.lines[0]);
    assert!(
        (widened - 16.0).abs() <= 0.5,
        "four clusters at 4px should add 16px, added {widened}"
    );
}

#[test]
fn zero_tracking_shapes_exactly_as_normal_does() {
    let normal = shape_tracked("normal", "abcd", 320);
    let zero = shape_tracked("0px", "abcd", 320);
    assert!(
        (line_width(&normal.lines[0]) - line_width(&zero.lines[0])).abs() <= 0.01,
        "`normal` is zero tracking, so it must shape identically to `0px`"
    );
}

#[test]
fn negative_tracking_tightens_the_line() {
    let plain = shape_tracked("normal", "abcd", 320);
    let tight = shape_tracked("-1px", "abcd", 320);
    assert!(
        line_width(&tight.lines[0]) < line_width(&plain.lines[0]) - 1.0,
        "negative tracking should pull the clusters together"
    );
}

/// Tracking reaches Cosmic Text as a shaping attribute, so the line breaker
/// works on the widened advances instead of breaking as if they were narrower.
#[test]
fn tracking_moves_the_wrap_point() {
    let plain = shape_tracked("normal", "aaaa aaaa", 90);
    assert_eq!(
        plain.lines.len(),
        1,
        "the untracked text should fit this width on one line"
    );

    let tracked = shape_tracked("4px", "aaaa aaaa", 90);
    assert!(
        tracked.lines.len() > 1,
        "tracking should push the text past the same width, got {} line(s)",
        tracked.lines.len()
    );
}

#[test]
fn the_measure_key_records_the_tracking() {
    let html = concat!(
        "<style>",
        "html, body { display: flex; width: 100%; height: 100%; margin: 0; }",
        "body { flex-direction: column; }",
        "div { display: block; width: 320px; font-size: 16px; line-height: 20px; }",
        "#b { letter-spacing: 3px; }",
        "</style>",
        "<div id=\"a\">ab</div><div id=\"b\">ab</div>"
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
    // Same authored text at the same width: only the tracking tells the two
    // shapes apart, so the key has to carry it.
    assert_eq!(keys[0].text, keys[1].text);
    assert_eq!(keys[0].width_bucket, keys[1].width_bucket);
    assert_eq!(keys[0].letter_spacing_bits, 0.0f32.to_bits());
    assert_eq!(keys[1].letter_spacing_bits, 3.0f32.to_bits());
}

/// Tracking is inherited, and inside a shared inline formatting context each
/// span shapes under its own value rather than the context root's.
#[test]
fn an_inline_span_tracks_on_its_own() {
    let html = concat!(
        "<style>",
        "html, body { display: flex; width: 100%; height: 100%; margin: 0; }",
        "body { flex-direction: column; }",
        "#mixed { display: flex; width: 500px; font-size: 16px; line-height: 20px; }",
        "#tracked { letter-spacing: 5px; }",
        "</style>",
        "<div id=\"mixed\">mm<span id=\"tracked\">mm</span></div>"
    );
    let (world, entity) = input_canvas(html, 640, 320);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();

    let mixed = node_index(&world, entity, "#mixed");
    let span = node_index(&world, entity, "#tracked");
    let plain_text = state.dom().node(mixed).children[0];
    let tracked_text = state.dom().node(span).children[0];

    let advance = |node: u32| -> f32 {
        state
            .shaped_text
            .get(&node)
            .expect("both runs should be shaped")
            .lines
            .iter()
            .flat_map(|line| &line.glyphs)
            .map(|glyph| glyph.advance_width)
            .sum()
    };
    let plain = advance(plain_text);
    let tracked = advance(tracked_text);
    assert!(
        (tracked - plain - 10.0).abs() <= 0.5,
        "two tracked clusters should advance 10px further than {plain}, advanced {tracked}"
    );
}
