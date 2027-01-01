use super::*;
fn paragraph(text: &str, class: &str) -> String {
    format!(
        r#"<style>
            html, body {{ width:100%; height:100%; margin:0; }}
            body {{ display:flex; flex-direction:column; }}
            #paragraph {{ display:block; width:326px; font-size:13px; line-height:19.5px; }}
            #paragraph.flex {{ display:flex; flex-direction:column; gap:12px; }}
            #paragraph.grid {{ display:grid; grid-template-columns:1fr; gap:12px; }}
            #time {{ font-size:9px; }}
            #paragraph.boxed #time {{ width:81px; height:32px; }}
            #paragraph.inline-block #time {{ display:inline-block; width:81px; height:32px; }}
        </style>
        <div id="paragraph" class="{class}"><span id="content">{text}</span> <span id="time">18:00</span></div>"#
    )
}

#[test]
fn inline_spans_ignore_explicit_dimensions_while_inline_block_honours_them() {
    let (mut world, entity) = input_canvas(&paragraph("Ready", ""), 640, 240);
    let parent = node_index(&world, entity, "#paragraph");
    let time = node_index(&world, entity, "#time");

    // Non-replaced `display: inline` ignores width/height and stays in the IFC (CSS 2.1 §10.2/§10.5).
    for boxed in [true, false, true] {
        with_canvas_mut(&mut world, entity, |world, state| {
            state.write_class_slot(world, parent, "boxed", boxed);
        });
        placeholder_frame(&mut world);
        let state = canvas(&world, entity);
        assert!(state.inline_layout.contexts.contains_key(&parent));
        let bounds = state.layout_rect(&world, time).unwrap();
        assert!(
            bounds.width() < 80.0 && bounds.height() < 30.0,
            "inline span ignores explicit 81x32 dimensions: {bounds:?}"
        );
    }

    // `display: inline-block` honours width/height as an atomic inline box in the IFC.
    with_canvas_mut(&mut world, entity, |world, state| {
        state.write_class_slot(world, parent, "boxed", false);
        state.write_class_slot(world, parent, "inline-block", true);
    });
    placeholder_frame(&mut world);
    let state = canvas(&world, entity);
    assert!(state.inline_layout.contexts.contains_key(&parent));
    let bounds = state.layout_rect(&world, time).unwrap();
    assert_eq!([bounds.width(), bounds.height()], [81.0, 32.0]);
}

#[test]
fn bound_spans_share_a_wrapping_paragraph_like_authored_spans() {
    let (mut dynamic, entity) = input_canvas(&paragraph("", ""), 640, 240);
    for text in [
        "We found the missing container. Are you ready to review the evidence?",
        "Ready",
        "",
        "A considerably longer message wraps again while its timestamp follows the final word.",
    ] {
        with_canvas_mut(&mut dynamic, entity, |world, state| {
            let handle = state.element_handle(world, "content").unwrap();
            acacia_ui_mount::set_presentation_text(world, state, handle, text).unwrap();
        });
        placeholder_frame(&mut dynamic);
        let (mut authored, authored_entity) = input_canvas(&paragraph(text, ""), 640, 240);
        placeholder_frame(&mut authored);
        for selector in ["#paragraph", "#content", "#time"] {
            let actual = node_index(&dynamic, entity, selector);
            let expected = node_index(&authored, authored_entity, selector);
            let actual = canvas(&dynamic, entity).layout_rect(&dynamic, actual).unwrap();
            let expected = canvas(&authored, authored_entity)
                .layout_rect(&authored, expected)
                .unwrap();
            assert_close(actual.x(), expected.x(), selector);
            assert_close(actual.y(), expected.y(), selector);
            assert_close(actual.height(), expected.height(), selector);
        }
        let state = canvas(&dynamic, entity);
        let parent = state.query_selector(&dynamic, "#paragraph").unwrap();
        let time = state.query_selector(&dynamic, "#time").unwrap();
        assert!(state.inline_layout.contexts.contains_key(&parent));
        if text.starts_with("We found") {
            let parent = state.layout_rect(&dynamic, parent).unwrap();
            let time = state.layout_rect(&dynamic, time).unwrap();
            // Two lines: the first its 19.5px line height, the second 21px, as
            // the 9px timestamp reaches lower on the baseline it shares with
            // the 13px text: its 3px descent, on whole pixels, and 3.75px of
            // half-leading against the 13px text's 4px and 1.25px.
            assert_eq!(
                parent.height(),
                19.5 + 21.0,
                "message and timestamp fit two lines: {parent:?}"
            );
            assert!(
                time.x() > parent.x() + 200.0,
                "timestamp follows the last word: {time:?}"
            );
        }
    }
}

#[test]
fn span_paragraphs_follow_display_changes_without_reparenting_the_document() {
    let (mut world, entity) = input_canvas(&paragraph("Ready", "flex"), 640, 240);
    let parent = node_index(&world, entity, "#paragraph");
    let content = node_index(&world, entity, "#content");
    let time = node_index(&world, entity, "#time");
    let topology: Vec<(Entity, Vec<Entity>)> = {
        let state = canvas(&world, entity);
        let views = UIWorldViews::new(&world);
        let tree = views.tree(&state);
        tree.pre_order()
            .map(|node| (node, tree.children(node).to_vec()))
            .collect()
    };
    for class in ["flex", "", "grid", "", "flex"] {
        with_canvas_mut(&mut world, entity, |world, state| {
            state.write_class_slot(world, parent, "flex", class == "flex");
            state.write_class_slot(world, parent, "grid", class == "grid");
        });
        placeholder_frame(&mut world);
        let state = canvas(&world, entity);
        let body = state.layout_rect(&world, content).unwrap();
        let stamp = state.layout_rect(&world, time).unwrap();
        assert_eq!(state.inline_layout.contexts.contains_key(&parent), class.is_empty());
        if class.is_empty() {
            assert!(
                stamp.x() >= body.x() + body.width() + 7.0,
                "The authored space separates the spans"
            );
            // On one baseline, the smaller font's content area lies inside
            // the larger one's (CSS 2.1 §10.6.1, §10.8.1).
            assert!(
                stamp.y() >= body.y() && stamp.y() + stamp.height() <= body.y() + body.height() + 0.01,
                "same paragraph line: {body:?} {stamp:?}"
            );
        } else {
            assert!(
                stamp.y() >= body.y() + body.height() + 11.5,
                "{class}: {body:?} {stamp:?}"
            );
        }
        let views = UIWorldViews::new(&world);
        let tree = views.tree(&state);
        let actual_topology: Vec<(Entity, Vec<Entity>)> = tree
            .pre_order()
            .map(|node| (node, tree.children(node).to_vec()))
            .collect();
        assert_eq!(actual_topology, topology);
    }
}
