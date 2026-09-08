/// The advance width a shaped line occupies, which `ShapedText::width` does not
/// report for inline-managed text (inline layout overwrites it with the node's
/// box width).
fn line_width(line: &acacia_ui_text::ShapedLine) -> f32 {
    line.glyphs
        .iter()
        .map(|glyph| glyph.layout_x + glyph.advance_width)
        .fold(0.0, f32::max)
}

/// Lay out one `320px`-wide `div` carrying `text` under `white_space` and return
/// the shape of its text child.
fn shape_under(white_space: &str, text: &str) -> ShapedText {
    let html = format!(
        concat!(
            "<style>",
            "html, body {{ display: flex; width: 100%; height: 100%; margin: 0; }}",
            "body {{ flex-direction: column; }}",
            "#t {{ display: flex; width: 320px; font-size: 16px; line-height: 20px; ",
            "white-space: {}; }}",
            "</style>",
            "<div id=\"t\">{}</div>"
        ),
        white_space, text
    );
    let (world, entity) = input_canvas(&html, 640, 320);
    let store = world.resource::<UiDocumentStore>();
    let state = store.get(entity).unwrap();
    let element = node_index(&world, entity, "#t");
    let text_node = state.dom().node(element).children[0];
    state
        .shaped_text
        .get(&text_node)
        .unwrap_or_else(|| panic!("{white_space} text should be shaped"))
        .clone()
}

#[test]
fn normal_collapses_runs_and_authored_breaks_onto_one_line() {
    let collapsed = shape_under("normal", "a   b\nc");
    assert_eq!(collapsed.lines.len(), 1);
    // Both the authored run and the authored break became one separating space,
    // so this shapes exactly like the already-collapsed text.
    let reference = shape_under("normal", "a b c");
    assert!(
        (line_width(&collapsed.lines[0]) - line_width(&reference.lines[0])).abs() <= 0.5,
        "collapsed width {} should match {}",
        line_width(&collapsed.lines[0]),
        line_width(&reference.lines[0])
    );
}

#[test]
fn pre_preserves_authored_breaks_and_spaces() {
    let preserved = shape_under("pre", "a   b\nc");
    assert_eq!(preserved.lines.len(), 2);
    let collapsed = shape_under("normal", "a b");
    assert!(
        line_width(&preserved.lines[0]) > line_width(&collapsed.lines[0]) + 1.0,
        "preserved run {} should be wider than collapsed {}",
        line_width(&preserved.lines[0]),
        line_width(&collapsed.lines[0])
    );
}

#[test]
fn pre_line_keeps_the_break_but_collapses_the_run() {
    let preserved = shape_under("pre-line", "a   b\nc");
    assert_eq!(preserved.lines.len(), 2);
    let collapsed = shape_under("normal", "a b");
    assert!(
        (line_width(&preserved.lines[0]) - line_width(&collapsed.lines[0])).abs() <= 0.5,
        "pre-line first line {} should match collapsed {}",
        line_width(&preserved.lines[0]),
        line_width(&collapsed.lines[0])
    );
}

#[test]
fn nowrap_refuses_to_break_a_line_that_does_not_fit() {
    let text = "wrapping happens here when the container is far too narrow for it";
    assert!(shape_under("normal", text).lines.len() > 1);

    let unwrapped = shape_under("nowrap", text);
    assert_eq!(unwrapped.lines.len(), 1);
    // Refusing to wrap means overflowing the 320px container rather than
    // reporting a narrower line.
    assert!(
        line_width(&unwrapped.lines[0]) > 320.0,
        "nowrap line {} should overflow the container",
        line_width(&unwrapped.lines[0])
    );
}

#[test]
fn pre_refuses_to_wrap_but_still_breaks_where_the_source_does() {
    let text = "wrapping happens here when the container is far too narrow for it\nsecond";
    let shape = shape_under("pre", text);
    assert_eq!(shape.lines.len(), 2);
    assert!(line_width(&shape.lines[0]) > 320.0);
    assert!(line_width(&shape.lines[1]) < 320.0);
}

#[test]
fn pre_wrap_and_break_spaces_preserve_spaces_and_still_wrap() {
    let text = "wrapping happens here when the container is far too narrow for it";
    let collapsed = line_width(&shape_under("normal", "wrapping happens").lines[0]);
    for mode in ["pre-wrap", "break-spaces"] {
        assert!(
            shape_under(mode, text).lines.len() > 1,
            "{mode} should wrap"
        );
        let preserved = line_width(&shape_under(mode, "wrapping   happens").lines[0]);
        assert!(
            preserved > collapsed + 1.0,
            "{mode} run {preserved} should be wider than collapsed {collapsed}"
        );
    }
}

#[test]
fn the_measure_key_records_the_mode() {
    let html = concat!(
        "<style>",
        "html, body { display: flex; width: 100%; height: 100%; margin: 0; }",
        "body { flex-direction: column; }",
        "div { display: flex; width: 320px; font-size: 16px; line-height: 20px; }",
        "#b { white-space: pre; }",
        "</style>",
        "<div id=\"a\">a  b</div><div id=\"b\">a  b</div>"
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
    // Same authored text, different modes: the key has to tell the two shapes
    // apart or the measure cache serves one for the other.
    assert_eq!(keys[0].text, keys[1].text);
    assert_eq!(keys[0].white_space, acacia_ui_style::WhiteSpace::Normal);
    assert_eq!(keys[1].white_space, acacia_ui_style::WhiteSpace::Pre);
    assert_ne!(keys[0], keys[1]);
}

#[test]
fn a_blank_text_node_still_lays_out_lines_when_breaks_are_preserved() {
    // No non-blank text means no shared inline formatting context, so this text
    // shapes on its own -- and `pre` must still give it its authored lines.
    let shape = shape_under("pre", "\n\n");
    assert!(
        shape.lines.len() > 1,
        "preserved breaks should lay out lines, got {}",
        shape.lines.len()
    );

    let collapsed = shape_under("normal", "\n\n");
    assert!(
        collapsed.lines.len() <= 1,
        "collapsed blank text should not lay out lines, got {}",
        collapsed.lines.len()
    );
}
