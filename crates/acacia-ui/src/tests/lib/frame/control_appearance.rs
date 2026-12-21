#[test]
fn authored_control_appearance_keeps_toggle_input_and_checked_children() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { width: 100%; height: 100%; margin: 0; padding: 0; }
#wrap { position: relative; width: 24px; height: 24px; }
#custom { appearance: none; position: absolute; left: 0; top: 0; width: 24px; height: 24px; }
#mark { position: absolute; left: 0; top: 0; width: 12px; height: 12px; background-color: transparent;
  pointer-events: none; }
#custom:checked + #mark { background-color: red; }
</style></head><body><div id="wrap"><input id="custom" type="checkbox"><div id="mark"></div></div></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let custom = node_index(&world, entity, "#custom");
    let mark = node_index(&world, entity, "#mark");
    pointer_frame(&mut world, [10.0, 10.0], &["LeftButton"]);
    pointer_frame(&mut world, [10.0, 10.0], &[]);
    ui_paint_system(&mut world);
    assert!(canvas(&world, entity).is_checked(&world, custom));
    assert!(control_rects(&world, entity, custom).is_empty());
    assert!(node_rect_count(&world, entity, mark) > 0);
    assert_eq!(
        canvas(&world, entity).style(&world, mark).appearance,
        acacia_ui_style::Appearance::None
    );
    assert_eq!(canvas(&world, entity).focused_node, Some(custom));
    key_frame(&mut world, [10.0, 10.0], &["Space"]);
    assert!(!canvas(&world, entity).is_checked(&world, custom));
}

#[test]
fn authored_control_appearance_keeps_slider_drag_and_keys_inside_its_content_track() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { width: 100%; height: 100%; margin: 0; padding: 0; }
#custom { appearance: none; box-sizing: border-box; width: 100px; height: 22px; margin: 0; padding: 0 6px; }
</style></head><body><input id="custom" type="range" min="0" max="100"></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let slider = node_index(&world, entity, "#custom");
    for (x, value) in [(6.0, "0"), (28.0, "25"), (94.0, "100"), (160.0, "100")] {
        pointer_frame(&mut world, [x, 10.0], &["LeftButton"]);
        assert_eq!(
            canvas(&world, entity).value_at(&world, slider, "value").as_deref(),
            Some(value)
        );
    }
    pointer_frame(&mut world, [94.0, 10.0], &[]);
    key_frame(&mut world, [94.0, 10.0], &["ArrowLeft"]);
    assert_eq!(
        canvas(&world, entity).value_at(&world, slider, "value").as_deref(),
        Some("99")
    );
    ui_paint_system(&mut world);
    assert!(control_rects(&world, entity, slider).is_empty());
    assert!(
        canvas(&world, entity)
            .geometry_cache
            .get(slider)
            .unwrap()
            .control_parts
            .is_empty()
    );
}

#[test]
fn authored_control_appearance_preserves_text_caret_and_selection() {
    let doc = r#"<!DOCTYPE html><html><head><style>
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
        canvas(&world, entity).direct_text_content(&world, input).as_deref(),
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
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { width: 100%; height: 100%; margin: 0; padding: 0; }
#custom { appearance: none; width: 24px; height: 24px; }
#custom:checked { appearance: auto; }
</style></head><body><input id="custom" type="checkbox"></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let custom = node_index(&world, entity, "#custom");
    ui_paint_system(&mut world);
    assert!(control_rects(&world, entity, custom).is_empty());
    pointer_frame(&mut world, [10.0, 10.0], &["LeftButton"]);
    pointer_frame(&mut world, [10.0, 10.0], &[]);
    ui_paint_system(&mut world);
    assert!(!control_rects(&world, entity, custom).is_empty());
}
