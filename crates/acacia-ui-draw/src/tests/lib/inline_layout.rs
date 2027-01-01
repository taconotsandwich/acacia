#[test]
fn mixed_text_and_inline_element_share_source_order() {
    let html = r#"
        <style>
            html, body { display: flex; width: 100%; height: 100%; margin: 0; }
            body { flex-direction: column; }
            #mixed {
                display: flex;
                width: 500px;
                font-size: 20px;
                line-height: 24px;
                color: #ff0000;
            }
            #middle { color: #00ff00; font-weight: 700; }
        </style>
        <div id="mixed">before<span id="middle">middle</span>after</div>
    "#;
    let (mut world, entity) = input_canvas(html, 640, 160);
    let mixed = node_index(&world, entity, "#mixed");
    let middle = node_index(&world, entity, "#middle");

    {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(entity).unwrap();
        let views = UIWorldViews::new(&world);
        let tree = views.tree(state);
        let children = tree.children(mixed);
        assert_eq!(children.len(), 3);
        let before = children[0];
        let after = children[2];
        let middle_text = tree.children(middle)[0];
        assert!(tree.is_text(before));
        assert!(tree.is_text(after));

        let before_rect = state.layout_rect(&world, before).unwrap();
        let middle_rect = state.layout_rect(&world, middle_text).unwrap();
        let after_rect = state.layout_rect(&world, after).unwrap();
        // The loose text of the flex container is a flex item as tall as
        // its line; the span's text is in an inline formatting context, as
        // tall as its font's content area (CSS 2.1 §10.6.1). Half-leading
        // centres both on the same line.
        let centre = |rect: acacia_core::Rect| rect.y() + rect.height() / 2.0;
        assert_close(centre(before_rect), centre(middle_rect), "before/middle line");
        assert_close(centre(middle_rect), centre(after_rect), "middle/after line");
        assert!(before_rect.x() + before_rect.width() <= middle_rect.x() + 0.5);
        assert!(middle_rect.x() + middle_rect.width() <= after_rect.x() + 0.5);

        assert_eq!(tree.style(middle_text).font_weight, 700);
        let middle_shape = state.shaped_text(&world, middle_text).unwrap();
        assert_eq!(middle_shape.lines.len(), 1);
        assert_close(middle_shape.width, middle_rect.width(), "middle shape width");
    }

    ui_paint_system(&mut world);
    let draw_list = world.resource::<UIDrawList>();
    assert!(draw_list
        .text_instances
        .iter()
        .any(|glyph| glyph.color[0] > 0.9 && glyph.color[1] < 0.1));
    assert!(draw_list
        .text_instances
        .iter()
        .any(|glyph| glyph.color[0] < 0.1 && glyph.color[1] > 0.9));
}

#[test]
fn wrapping_inline_element_uses_exact_fragments_for_layout_paint_and_hit_test() {
    let html = r#"
        <style>
            html, body { display: flex; width: 100%; height: 100%; margin: 0; }
            body { flex-direction: column; }
            #mixed {
                display: block;
                width: 110px;
                font-size: 18px;
                line-height: 22px;
            }
            #middle { background-color: #00ff00; }
        </style>
        <div id="mixed">before <span id="middle">middle words wrap across lines</span> after</div>
    "#;
    let (mut world, entity) = input_canvas(html, 320, 240);
    let middle = node_index(&world, entity, "#middle");

    let (middle_rect, fragments) = {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(entity).unwrap();
        let middle_rect = state.layout_rect(&world, middle).unwrap();
        let fragments = state.inline_layout.fragments(middle).to_vec();
        assert!(
            fragments.len() > 1,
            "wrapping inline element should own multiple visual fragments: {fragments:?}"
        );
        let left = fragments
            .iter()
            .map(|fragment| fragment.x())
            .fold(f32::INFINITY, f32::min);
        let top = fragments
            .iter()
            .map(|fragment| fragment.y())
            .fold(f32::INFINITY, f32::min);
        let right = fragments
            .iter()
            .map(|fragment| fragment.x() + fragment.width())
            .fold(f32::NEG_INFINITY, f32::max);
        let bottom = fragments
            .iter()
            .map(|fragment| fragment.y() + fragment.height())
            .fold(f32::NEG_INFINITY, f32::max);
        assert_close(left, 0.0, "fragment union left");
        assert_close(top, 0.0, "fragment union top");
        assert_close(right, middle_rect.width(), "fragment union right");
        assert_close(bottom, middle_rect.height(), "fragment union bottom");

        let first = fragments[0];
        let point = [
            middle_rect.x() + first.x() + first.width() * 0.5,
            middle_rect.y() + first.y() + first.height() * 0.5,
        ];
        assert_eq!(hit_test_canvas_at(&world, state, point), Some(middle));
        (middle_rect, fragments)
    };

    ui_paint_system(&mut world);
    let draw_list = world.resource::<UIDrawList>();
    let green_rects: Vec<_> = draw_list
        .rect_instances
        .iter()
        .filter(|rect| rect.color[0] < 0.1 && rect.color[1] > 0.9 && rect.color[2] < 0.1)
        .collect();
    assert_eq!(green_rects.len(), fragments.len());
    for fragment in fragments {
        assert!(green_rects.iter().any(|rect| {
            (rect.position[0] - (middle_rect.x() + fragment.x())).abs() <= 0.5
                && (rect.position[1] - (middle_rect.y() + fragment.y())).abs() <= 0.5
                && (rect.size[0] - fragment.width()).abs() <= 0.5
                && (rect.size[1] - fragment.height()).abs() <= 0.5
        }));
    }
}

#[test]
fn css_fragmentation_3_5_4_a_sliced_inline_box_has_its_start_edge_first_and_end_edge_last() {
    let html = r#"
        <style>
            html, body { display: flex; width: 100%; height: 100%; margin: 0; }
            body { flex-direction: column; }
            #mixed { display: block; width: 110px; font-size: 18px; line-height: 22px; }
            #middle { border-left: 4px solid #ff0000; border-right: 6px solid #ff0000; }
        </style>
        <div id="mixed">before <span id="middle">middle words wrap across lines</span> after</div>
    "#;
    let (mut world, entity) = input_canvas(html, 320, 240);
    let middle = node_index(&world, entity, "#middle");
    let fragments = {
        let store = world.resource::<UIDocumentStore>();
        let state = store.get(entity).unwrap();
        state.inline_layout.fragments(middle).len()
    };
    assert!(fragments > 2, "the span wraps over at least three lines: {fragments}");

    ui_paint_system(&mut world);
    let draw_list = world.resource::<UIDrawList>();
    let mut rings: Vec<_> = draw_list
        .rect_instances
        .iter()
        .filter(|rect| rect.color[0] > 0.9 && rect.color[1] < 0.1 && rect.border_widths.iter().any(|w| *w > 0.0))
        .collect();
    rings.sort_by(|a, b| a.position[1].total_cmp(&b.position[1]));
    let sides: Vec<[f32; 2]> = rings
        .iter()
        .map(|rect| [rect.border_widths[3], rect.border_widths[1]])
        .collect();
    assert_eq!(
        sides.first(),
        Some(&[4.0, 0.0]),
        "the first line has only the start edge: {sides:?}"
    );
    assert_eq!(
        sides.last(),
        Some(&[0.0, 6.0]),
        "the last line has only the end edge: {sides:?}"
    );
    assert!(
        sides[1..sides.len() - 1].is_empty(),
        "a line between them has no edge, so no ring: {sides:?}"
    );
}
