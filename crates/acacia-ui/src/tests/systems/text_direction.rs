// What an authored `direction` does: which way a paragraph is laid out, and
// what has to reshape when it changes.

/// Lay out one `div` carrying `text` under `css` and return the shape of its
/// first text node.
fn shaped_direction(css: &str, text: &str) -> ShapedText {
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

/// An authored direction reaches the shaper: the paragraph is laid out the way
/// the author asked rather than the way its own text reads.
#[test]
pub(super) fn an_authored_direction_reaches_the_shaper() {
    assert!(
        !shaped_direction("", "abc").lines[0].rtl,
        "latin text reads left to right on its own"
    );
    assert!(
        shaped_direction("direction: rtl;", "abc").lines[0].rtl,
        "an authored rtl should lay the same text out right to left"
    );
    assert!(
        !shaped_direction("direction: ltr;", "abc").lines[0].rtl,
        "an authored ltr should leave it as it was"
    );
    assert!(
        !shaped_direction("direction: ltr;", "\u{05d0}\u{05d1}").lines[0].rtl,
        "an authored ltr should override the direction hebrew reads in"
    );
}

/// The direction is the block container's decision, so it reaches the runs of
/// an inline formatting context the same way it reaches a text node of its own.
#[test]
fn an_inline_context_takes_the_direction_of_the_block_it_flows_in() {
    let shaped = shaped_direction("direction: rtl;", "aa<span>bb</span>cc");

    assert!(
        shaped.lines.iter().all(|line| line.rtl),
        "every line of the paragraph reads right to left"
    );
}

/// The direction changes how the text is laid out, so it belongs to the key a
/// measured shape is cached under: two directions must never share one entry.
#[test]
fn the_measure_key_tells_two_directions_apart() {
    let ltr = acacia_ui_style::ComputedStyle {
        direction: acacia_ui_style::Direction::Ltr,
        ..acacia_ui_style::ComputedStyle::default()
    };
    let rtl = acacia_ui_style::ComputedStyle {
        direction: acacia_ui_style::Direction::Rtl,
        ..ltr.clone()
    };

    let key = |style: &acacia_ui_style::ComputedStyle| {
        text_measure_key(
            0,
            100,
            "abc",
            style,
            text_direction(style),
            acacia_ui_text::LineOverflow::Clip,
        )
    };
    assert_ne!(
        key(&ltr),
        key(&rtl),
        "a text whose direction changed must reshape"
    );
    assert_eq!(key(&ltr), key(&ltr), "the same style keys the same shape");
}

/// The key an inline run is cached under records the direction its lines were
/// shaped in, which is the block container's. A span that states another one
/// does not lay the paragraph out, so it must not key it either: the shape and
/// the key would then disagree and a repaint would serve a stale run.
#[test]
fn an_inline_run_keys_on_the_direction_its_paragraph_was_shaped_in() {
    let directions = |css: &str| {
        let html = format!(
            concat!(
                "<style>",
                "html, body {{ display: flex; width: 100%; height: 100%; margin: 0; }}",
                "body {{ flex-direction: column; }}",
                "div {{ display: flex; width: 320px; font-size: 16px; line-height: 20px; {} }}",
                "span {{ direction: ltr; }}",
                "</style>",
                "<div id=\"t\">aa<span>bb</span></div>"
            ),
            css
        );
        let (world, entity) = input_canvas(&html, 640, 320);
        let element = node_index(&world, entity, "#t");
        let store = world.resource::<UiDocumentStore>();
        let state = store
            .get(entity)
            .expect("the canvas should hold a document");
        let node = state.dom().node(element).children[0];
        state
            .shaped_text_keys
            .get(&node)
            .expect("an inline run should have a shape key")
            .direction
    };

    assert_eq!(
        directions("direction: ltr;"),
        acacia_ui_text::Direction::Ltr
    );
    assert_eq!(
        directions("direction: rtl;"),
        acacia_ui_text::Direction::Rtl
    );
}
