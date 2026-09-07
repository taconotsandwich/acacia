/// Lay out one `width`-wide `div` carrying `text` under `word-spacing` and
/// return the shape of its text child.
fn shape_worded(word_spacing: &str, text: &str, width: u32) -> ShapedText {
    let html = format!(
        concat!(
            "<style>",
            "html, body {{ display: flex; width: 100%; height: 100%; margin: 0; }}",
            "body {{ flex-direction: column; }}",
            "#t {{ display: flex; width: {}px; font-size: 16px; line-height: 20px; ",
            "word-spacing: {}; }}",
            "</style>",
            "<div id=\"t\">{}</div>"
        ),
        width, word_spacing, text
    );
    let (world, entity) = input_canvas(&html, 640, 320);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();
    let element = node_index(&world, entity, "#t");
    let text_node = state.dom().node(element).children[0];
    state
        .shaped_text
        .get(&text_node)
        .unwrap_or_else(|| panic!("word-spacing: {word_spacing} text should be shaped"))
        .clone()
}

#[test]
fn word_spacing_widens_the_line_once_per_separator() {
    let plain = shape_worded("normal", "ab cd ef", 320);
    let spaced = shape_worded("5px", "ab cd ef", 320);

    let widened = line_width(&spaced.lines[0]) - line_width(&plain.lines[0]);
    assert!(
        (widened - 10.0).abs() <= 0.5,
        "two separators at 5px should add 10px, added {widened}"
    );
}

#[test]
fn zero_word_spacing_shapes_exactly_as_normal_does() {
    let normal = shape_worded("normal", "ab cd ef", 320);
    let zero = shape_worded("0px", "ab cd ef", 320);
    assert!(
        (line_width(&normal.lines[0]) - line_width(&zero.lines[0])).abs() <= 0.01,
        "`normal` is zero word spacing, so it must shape identically to `0px`"
    );
}

#[test]
fn negative_word_spacing_tightens_the_separators() {
    let plain = shape_worded("normal", "ab cd ef", 320);
    let tight = shape_worded("-2px", "ab cd ef", 320);
    assert!(
        line_width(&tight.lines[0]) < line_width(&plain.lines[0]) - 3.0,
        "negative word spacing should pull the words together"
    );
}

/// A collapsed white-space run is one prepared space, so it takes one gap
/// however many spaces were authored.
#[test]
fn a_collapsed_run_takes_exactly_one_gap() {
    let single = shape_worded("6px", "ab cd", 320);
    let collapsed = shape_worded("6px", "ab \n\t  cd", 320);
    assert!(
        (line_width(&single.lines[0]) - line_width(&collapsed.lines[0])).abs() <= 0.5,
        "a collapsed run must not earn a gap per authored space"
    );
}

/// A no-break space is a word separator that never collapses, so preparation has
/// to leave it alone for word spacing to land on it.
#[test]
fn a_no_break_space_survives_preparation_and_takes_a_gap() {
    let plain = shape_worded("normal", "ab\u{a0}cd", 320);
    let spaced = shape_worded("7px", "ab\u{a0}cd", 320);
    let widened = line_width(&spaced.lines[0]) - line_width(&plain.lines[0]);
    assert!(
        (widened - 7.0).abs() <= 0.5,
        "the nbsp should take one 7px gap, took {widened}"
    );
}

/// Word spacing reaches Cosmic Text as a shaping attribute, so the line breaker
/// works on the widened separators instead of breaking as if they were narrower.
#[test]
fn word_spacing_moves_the_wrap_point() {
    let plain = shape_worded("normal", "aaaa aaaa", 90);
    assert_eq!(
        plain.lines.len(),
        1,
        "the unspaced text should fit this width on one line"
    );

    let spaced = shape_worded("30px", "aaaa aaaa", 90);
    assert!(
        spaced.lines.len() > 1,
        "word spacing should push the text past the same width, got {} line(s)",
        spaced.lines.len()
    );
}

#[test]
fn the_measure_key_records_the_word_spacing() {
    let html = concat!(
        "<style>",
        "html, body { display: flex; width: 100%; height: 100%; margin: 0; }",
        "body { flex-direction: column; }",
        "div { display: block; width: 320px; font-size: 16px; line-height: 20px; }",
        "#b { word-spacing: 4px; }",
        "</style>",
        "<div id=\"a\">a b</div><div id=\"b\">a b</div>"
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
    // Same authored text at the same width: only the word spacing tells the two
    // shapes apart, so the key has to carry it.
    assert_eq!(keys[0].text, keys[1].text);
    assert_eq!(keys[0].width_bucket, keys[1].width_bucket);
    assert_eq!(keys[0].word_spacing_bits, 0.0f32.to_bits());
    assert_eq!(keys[1].word_spacing_bits, 4.0f32.to_bits());
}

/// Word spacing is inherited, and inside a shared inline formatting context each
/// span spaces its own separators rather than the context root's.
#[test]
fn an_inline_span_spaces_words_on_its_own() {
    let html = concat!(
        "<style>",
        "html, body { display: flex; width: 100%; height: 100%; margin: 0; }",
        "body { flex-direction: column; }",
        "#mixed { display: flex; width: 500px; font-size: 16px; line-height: 20px; }",
        "#spaced { word-spacing: 8px; }",
        "</style>",
        "<div id=\"mixed\">m m<span id=\"spaced\">m m</span></div>"
    );
    let (world, entity) = input_canvas(html, 640, 320);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();

    let mixed = node_index(&world, entity, "#mixed");
    let span = node_index(&world, entity, "#spaced");
    let plain_text = state.dom().node(mixed).children[0];
    let spaced_text = state.dom().node(span).children[0];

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
    let spaced = advance(spaced_text);
    assert!(
        (spaced - plain - 8.0).abs() <= 0.5,
        "one spaced separator should advance 8px further than {plain}, advanced {spaced}"
    );
}
