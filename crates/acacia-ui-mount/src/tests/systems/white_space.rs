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
    // Same authored text, different modes: the key has to tell the two shapes
    // apart or the measure cache serves one for the other.
    assert_eq!(keys[0].text, keys[1].text);
    assert_eq!(keys[0].white_space, acacia_text::WhiteSpace::Normal);
    assert_eq!(keys[1].white_space, acacia_text::WhiteSpace::Pre);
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

#[test]
fn nowrap_keeps_inline_blocks_and_replaced_boxes_on_one_line() {
    let html = concat!(
        "<style>",
        "html, body { margin: 0; }",
        "#row { display: block; width: 120px; white-space: nowrap; font-size: 16px; line-height: 20px; }",
        ".chip { display: inline-block; width: 60px; height: 20px; }",
        "</style>",
        "<div id=\"row\">",
        "<span id=\"a\" class=\"chip\"></span>",
        "<canvas id=\"b\" width=\"60\" height=\"20\"></canvas>",
        "<span id=\"c\" class=\"chip\"></span>",
        "</div>"
    );
    let (world, entity) = input_canvas(html, 400, 200);
    let state = canvas(&world, entity);
    let a = state.layout_rect(&world, node_index(&world, entity, "#a")).unwrap();
    let b = state.layout_rect(&world, node_index(&world, entity, "#b")).unwrap();
    let c = state.layout_rect(&world, node_index(&world, entity, "#c")).unwrap();
    assert!((a.y() - b.y()).abs() < 0.5, "a.y={} b.y={}", a.y(), b.y());
    assert!((b.y() - c.y()).abs() < 0.5, "b.y={} c.y={}", b.y(), c.y());
    assert!(b.x() >= a.x() + a.width() - 0.5, "b.x={} a.right={}", b.x(), a.x() + a.width());
    assert!(c.x() >= b.x() + b.width() - 0.5, "c.x={} b.right={}", c.x(), b.x() + b.width());
    assert!(c.x() + c.width() > 120.0, "cluster should overflow 120px container");
}

#[test]
fn nowrap_span_wraps_label_and_box_together_as_one_unit() {
    let html = concat!(
        "<style>",
        "html, body { margin: 0; }",
        "#host { display: block; width: 140px; font-size: 16px; line-height: 20px; }",
        "#unit { white-space: nowrap; }",
        "</style>",
        "<div id=\"host\">prefix text ",
        "<span id=\"unit\">label <canvas id=\"icon\" width=\"60\" height=\"20\"></canvas></span>",
        "</div>"
    );
    let (world, entity) = input_canvas(html, 400, 200);
    let state = canvas(&world, entity);
    let views = UIWorldViews::new(&world);
    let host = state.layout_rect(&world, node_index(&world, entity, "#host")).unwrap();
    let icon = state.layout_rect(&world, node_index(&world, entity, "#icon")).unwrap();
    let unit_node = node_index(&world, entity, "#unit");
    let label_text = views.tree(&state).children(unit_node)[0];
    let host_node = node_index(&world, entity, "#host");
    assert!(state.inline_layout.contexts.contains_key(&host_node));
    let label_shape = state.shaped_text(&world, label_text).expect("label text shaped");
    assert_eq!(label_shape.lines.len(), 1, "label should stay on one line");
    let label_rect = state.layout_rect(&world, label_text).expect("label text rect");
    assert!(
        label_rect.y() >= host.y() + 15.0,
        "nowrap unit should wrap onto the second line: label_rect={label_rect:?}, host={host:?}"
    );
    assert!(
        (icon.y() - label_rect.y()).abs() < 6.0,
        "icon (y={}) must stay on the same line as label (y={})",
        icon.y(),
        label_rect.y()
    );
    assert!(
        icon.x() >= label_rect.x() + label_rect.width() - 1.0,
        "icon.x={} should follow label right={}",
        icon.x(),
        label_rect.x() + label_rect.width()
    );
}

#[test]
fn pre_keeps_boxes_on_same_line_until_authored_newline() {
    let html = concat!(
        "<style>",
        "html, body { margin: 0; }",
        "#host { display: block; width: 100px; white-space: pre; font-size: 16px; line-height: 20px; }",
        "</style>",
        "<div id=\"host\">a<canvas id=\"first\" width=\"70\" height=\"20\"></canvas>b\n",
        "c<canvas id=\"second\" width=\"70\" height=\"20\"></canvas>d</div>"
    );
    let (world, entity) = input_canvas(html, 400, 200);
    let state = canvas(&world, entity);
    let first = state.layout_rect(&world, node_index(&world, entity, "#first")).unwrap();
    let second = state.layout_rect(&world, node_index(&world, entity, "#second")).unwrap();
    let host = state.layout_rect(&world, node_index(&world, entity, "#host")).unwrap();
    assert!(
        second.y() >= first.y() + 15.0,
        "authored newline should place second box on next line: first.y={}, second.y={}",
        first.y(),
        second.y()
    );
    let host_node = node_index(&world, entity, "#host");
    assert!(
        state.inline_layout.contexts.contains_key(&host_node),
        "host establishes IFC"
    );
    assert!(
        (first.y() - host.y()).abs() < 6.0,
        "first box should stay on line 1 despite overflowing: first.y={}, host.y={}",
        first.y(),
        host.y()
    );
    assert!(
        first.x() + first.width() - host.x() > 70.0,
        "first line should run past the box's start by more than the 70px canvas"
    );
}

#[test]
fn normal_parent_allows_wrap_between_adjacent_nowrap_spans() {
    let html = concat!(
        "<style>",
        "html, body { margin: 0; }",
        "#host { display: block; width: 110px; white-space: normal; font-size: 16px; line-height: 20px; }",
        ".nw { white-space: nowrap; }",
        ".chip { display: inline-block; width: 70px; height: 20px; }",
        "</style>",
        "<div id=\"host\">",
        "<span class=\"nw\"><span id=\"a\" class=\"chip\"></span></span>",
        "<span class=\"nw\"><span id=\"b\" class=\"chip\"></span></span>",
        "</div>"
    );
    let (world, entity) = input_canvas(html, 400, 200);
    let state = canvas(&world, entity);
    let a = state.layout_rect(&world, node_index(&world, entity, "#a")).unwrap();
    let b = state.layout_rect(&world, node_index(&world, entity, "#b")).unwrap();
    assert!(
        b.y() >= a.y() + 15.0,
        "normal common ancestor must allow wrapping between nowrap spans: a.y={}, b.y={}",
        a.y(),
        b.y()
    );
}

#[test]
fn css_white_space_preserves_whitespace_only_runs_around_block_children() {
    for (mode, preserves_break) in [
        ("normal", false),
        ("nowrap", false),
        ("pre", true),
        ("pre-wrap", true),
        ("pre-line", true),
        ("break-spaces", true),
    ] {
        let html = format!(
            "<style>body {{ margin: 0; white-space: {mode}; line-height: 20px; }}\
             div {{ display: block; height: 10px; }}</style>\
             <body> \n<div id=\"block\"></div> \n</body>"
        );
        let (world, entity) = input_canvas(&html, 200, 100);
        let node = node_index(&world, entity, "#block");
        let store = world.resource::<UIDocumentStore>();
        let rect = store.get(entity).unwrap().layout_rect(&world, node).unwrap();
        if preserves_break {
            assert!(rect.y() >= 20.0, "{mode} preserves the preceding blank line");
        } else {
            assert_eq!(rect.y(), 0.0, "{mode} collapses the preceding blank line");
        }
    }
}

#[test]
fn table_parts_drop_whitespace_only_text_whatever_its_white_space() {
    let mut placements = Vec::new();
    for mode in ["normal", "pre"] {
        let html = format!(
            "<style>body {{ margin: 0; }} table {{ border-spacing: 0; white-space: {mode}; }}\
             td {{ padding: 0; }}</style>\
             <table id=\"table\">\n  <tbody>\n    <tr>\n      <td id=\"cell\">x</td>\n    </tr>\n  </tbody>\n</table>"
        );
        let (world, entity) = input_canvas(&html, 200, 100);
        let state = canvas(&world, entity);
        let table = state.layout_rect(&world, node_index(&world, entity, "#table")).unwrap();
        let cell = state.layout_rect(&world, node_index(&world, entity, "#cell")).unwrap();
        assert_eq!((cell.x(), cell.y()), (table.x(), table.y()), "{mode}: the cell starts the table");
        placements.push((table.width(), table.height()));
    }
    assert_eq!(placements[0], placements[1], "pre lays out the table as normal does");
}

#[test]
fn whitespace_between_block_siblings_lays_out_no_line_under_normal_white_space() {
    for (mode, preserved) in [("normal", false), ("pre", true)] {
        let html = format!(
            "<style>body {{ margin: 0; line-height: 20px; }} #outer {{ white-space: {mode}; }}\
             #first, #second {{ height: 10px; }}</style>\
             <div id=\"outer\"><div id=\"first\"></div> <div id=\"second\"></div></div>"
        );
        let (world, entity) = input_canvas(&html, 200, 100);
        let state = canvas(&world, entity);
        let rect = |id| state.layout_rect(&world, node_index(&world, entity, id)).unwrap();
        let (outer, first, second) = (rect("#outer"), rect("#first"), rect("#second"));
        let gap = second.y() - (first.y() + first.height());
        if preserved {
            assert!(gap >= 20.0, "{mode}: the kept space lays out a line between the blocks");
        } else {
            assert_eq!(gap, 0.0, "{mode}: no line box between the blocks");
            assert_eq!(outer.height(), first.height() + second.height(), "{mode}: the space adds no height");
        }
    }
}
