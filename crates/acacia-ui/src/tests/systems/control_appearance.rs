#[test]
fn authored_control_appearance_keeps_toggle_input_and_checked_children() {
    let doc = r#"<html><head><style>
html, body { width: 100%; height: 100%; margin: 0; padding: 0; }
#custom { appearance: none; width: 24px; height: 24px; pointer-events: box-only; }
#mark { width: 12px; height: 12px; background-color: transparent; }
#custom:checked #mark { background-color: red; }
</style></head><body><toggle id="custom"><div id="mark"></div></toggle></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let custom = node_index(&world, entity, "#custom");
    let mark = node_index(&world, entity, "#mark");
    pointer_frame(&mut world, [10.0, 10.0], &["LeftButton"]);
    pointer_frame(&mut world, [10.0, 10.0], &[]);
    ui_paint_system(&mut world);
    assert!(canvas(&world, entity).is_checked(custom));
    assert!(control_rects(&world, entity, custom).is_empty());
    assert!(node_rect_count(&world, entity, mark) > 0);
    assert_eq!(
        canvas(&world, entity).style(mark).appearance,
        acacia_ui_style::Appearance::Auto
    );
    // A press takes no focus to a toggle, as in Slint, so Tab brings it there
    // for Space to flip it back.
    key_frame(&mut world, [10.0, 10.0], &["Tab"]);
    key_frame(&mut world, [10.0, 10.0], &["Space"]);
    assert!(!canvas(&world, entity).is_checked(custom));
}

#[test]
fn authored_control_appearance_keeps_slider_drag_and_keys_inside_its_content_track() {
    let doc = r#"<html><head><style>
html, body { width: 100%; height: 100%; margin: 0; padding: 0; }
#custom { appearance: none; box-sizing: border-box; width: 100px; height: 22px; padding: 0 6px; }
</style></head><body><slider id="custom" min="0" max="100"></slider></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let slider = node_index(&world, entity, "#custom");
    for (x, value) in [(6.0, "0"), (28.0, "25"), (94.0, "100"), (160.0, "100")] {
        pointer_frame(&mut world, [x, 10.0], &["LeftButton"]);
        assert_eq!(
            canvas(&world, entity).value_at(slider, "value"),
            Some(value)
        );
    }
    pointer_frame(&mut world, [94.0, 10.0], &[]);
    key_frame(&mut world, [94.0, 10.0], &["ArrowLeft"]);
    assert_eq!(canvas(&world, entity).value_at(slider, "value"), Some("99"));
    ui_paint_system(&mut world);
    assert!(control_rects(&world, entity, slider).is_empty());
}

#[test]
fn authored_control_appearance_preserves_text_caret_and_selection() {
    let doc = r#"<html><head><style>
html, body { width: 100%; height: 100%; margin: 0; padding: 0; }
input { appearance: none; width: 150px; height: 24px; }
</style></head><body><input id="text"></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let input = node_index(&world, entity, "#text");
    pointer_frame(&mut world, [10.0, 10.0], &["LeftButton"]);
    pointer_frame(&mut world, [10.0, 10.0], &[]);
    type_frame(&mut world, [10.0, 10.0], "hello");
    ui_layout_system(&mut world);
    ui_text_shaping_system(&mut world);
    ui_paint_system(&mut world);
    assert_eq!(
        canvas(&world, entity).direct_text_content(input).as_deref(),
        Some("hello")
    );
    assert!(!control_rects(&world, entity, input).is_empty());
    key_frame(&mut world, [10.0, 10.0], &["ShiftLeft", "Home"]);
    ui_paint_system(&mut world);
    let rects = control_rects(&world, entity, input);
    assert_eq!(rects.len(), 1, "a selection paints its highlight alone");
    assert!(
        rects[0].size[0] > 1.5,
        "the highlight spans the text, not a caret's width"
    );
}

#[test]
fn restoring_native_appearance_repaints_control_decoration() {
    let doc = r#"<html><head><style>
html, body { width: 100%; height: 100%; margin: 0; padding: 0; }
#custom { appearance: none; width: 24px; height: 24px; }
#custom:checked { appearance: auto; }
</style></head><body><toggle id="custom"></toggle></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let custom = node_index(&world, entity, "#custom");
    ui_paint_system(&mut world);
    assert!(control_rects(&world, entity, custom).is_empty());
    pointer_frame(&mut world, [10.0, 10.0], &["LeftButton"]);
    pointer_frame(&mut world, [10.0, 10.0], &[]);
    ui_paint_system(&mut world);
    assert!(!control_rects(&world, entity, custom).is_empty());
}

#[test]
fn authored_search_appearance_has_no_invisible_clear_button() {
    let doc = r#"<html><head><style>
html, body { width: 100%; height: 100%; margin: 0; padding: 0; }
input { appearance: none; width: 150px; height: 24px; }
</style></head><body><input id="search" type="search" value="query"></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let input = node_index(&world, entity, "#search");
    pointer_frame(&mut world, [140.0, 12.0], &["LeftButton"]);
    pointer_frame(&mut world, [140.0, 12.0], &[]);
    assert_eq!(
        canvas(&world, entity).direct_text_content(input).as_deref(),
        Some("query")
    );
    assert_eq!(canvas(&world, entity).focused_node, Some(input));
    key_frame(&mut world, [140.0, 12.0], &["Escape"]);
    assert_eq!(
        canvas(&world, entity).direct_text_content(input).as_deref(),
        Some("")
    );
}
