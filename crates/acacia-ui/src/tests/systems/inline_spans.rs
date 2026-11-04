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
        </style>
        <div id="paragraph" class="{class}"><span id="content">{text}</span> <span id="time">18:00</span></div>"#
    )
}

#[test]
fn a_row_of_boxes_mounts_no_node_for_the_indentation_between_them() {
    let (world, entity) = input_canvas(
        r#"<style>#row { display:flex; }</style>
        <div id="row">
            <label>Name</label>
            <div>Value</div>
        </div>"#,
        640,
        240,
    );
    let row = node_index(&world, entity, "#row");
    assert_eq!(canvas(&world, entity).dom().node(row).children.len(), 2);
}

#[test]
fn explicitly_sized_spans_keep_their_boxes_after_a_restyle() {
    let (mut world, entity) = input_canvas(&paragraph("Ready", ""), 640, 240);
    let parent = node_index(&world, entity, "#paragraph");
    let time = node_index(&world, entity, "#time");
    for boxed in [true, false, true] {
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap()
            .write_class_at(parent, "boxed", boxed);
        placeholder_frame(&mut world);
        let state = canvas(&world, entity);
        assert_eq!(state.inline_layout.contexts.contains_key(&parent), !boxed);
        if boxed {
            let bounds = state.layout_rect(time).unwrap();
            assert_eq!([bounds.width, bounds.height], [81.0, 32.0]);
        }
    }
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
        let state = dynamic
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap();
        let handle = state.element_handle("content").unwrap();
        crate::set_presentation_text(state, handle, text).unwrap();
        placeholder_frame(&mut dynamic);
        let (mut authored, authored_entity) = input_canvas(&paragraph(text, ""), 640, 240);
        placeholder_frame(&mut authored);
        for selector in ["#paragraph", "#content", "#time"] {
            let actual = node_index(&dynamic, entity, selector);
            let expected = node_index(&authored, authored_entity, selector);
            let actual = canvas(&dynamic, entity).layout_rect(actual).unwrap();
            let expected = canvas(&authored, authored_entity)
                .layout_rect(expected)
                .unwrap();
            assert_close(actual.x, expected.x, selector);
            assert_close(actual.y, expected.y, selector);
            assert_close(actual.height, expected.height, selector);
        }
        let state = canvas(&dynamic, entity);
        let parent = state.dom().query_selector("#paragraph").unwrap();
        let time = state.dom().query_selector("#time").unwrap();
        assert!(state.inline_layout.contexts.contains_key(&parent));
        if text.starts_with("We found") {
            let parent = state.layout_rect(parent).unwrap();
            let time = state.layout_rect(time).unwrap();
            assert!(
                parent.height <= 40.0,
                "message and timestamp fit two lines: {parent:?}"
            );
            assert!(
                time.x > parent.x + 200.0,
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
    let topology = canvas(&world, entity).dom().nodes.clone();
    for class in ["flex", "", "grid", "", "flex"] {
        let state = world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap();
        state.write_class_at(parent, "flex", class == "flex");
        state.write_class_at(parent, "grid", class == "grid");
        placeholder_frame(&mut world);
        let state = canvas(&world, entity);
        let body = state.layout_rect(content).unwrap();
        let stamp = state.layout_rect(time).unwrap();
        assert_eq!(
            state.inline_layout.contexts.contains_key(&parent),
            class.is_empty()
        );
        if class.is_empty() {
            assert!(
                stamp.x >= body.x + body.width + 7.0,
                "The authored space separates the spans"
            );
            assert_close(stamp.y, body.y, "same paragraph line");
        } else {
            assert!(
                stamp.y >= body.y + body.height + 11.5,
                "{class}: {body:?} {stamp:?}"
            );
        }
        for (actual, original) in state.dom().nodes.iter().zip(&topology) {
            assert_eq!(actual.children, original.children);
        }
    }
}
