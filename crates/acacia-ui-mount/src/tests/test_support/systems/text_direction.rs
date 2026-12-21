// What an authored `direction` does: which way a paragraph is laid out, and
// what has to reshape when it changes.

/// Lay out one `div` carrying `text` under `css` and return the shape of its
/// first text node.
pub fn shaped_direction(css: &str, text: &str) -> ShapedText {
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

/// An authored direction reaches the shaper: the paragraph is laid out the way
/// the author asked rather than the way its own text reads.
pub fn an_authored_direction_reaches_the_shaper() {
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
