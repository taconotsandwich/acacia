pub fn native_slider_click_on_track_sets_value() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#s { width: 100px; height: 10px; margin: 0; }
</style></head><body><input id="s" type="range"></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let s = node_index(&world, entity, "#s");

    // The 20px thumb's centre travels 10..90 along the 100px track, so 75%
    // of its travel is x = 70.
    pointer_frame(&mut world, [70.0, 5.0], &["LeftButton"]);
    let value: f32 = canvas(&world, entity)
        .value_at(&world, s, "value")
        .expect("value written")
        .parse()
        .unwrap();
    assert!(
        (value - 75.0).abs() < 1e-3,
        "click at 75% of the thumb's travel should set value ~75, got {value}"
    );
}

pub fn native_slider_keys_step_the_value() {
    assert_eq!(stepped_slider_value("ArrowUp"), "51");
    assert_eq!(stepped_slider_value("ArrowRight"), "51");
    assert_eq!(stepped_slider_value("ArrowDown"), "49");
    assert_eq!(stepped_slider_value("ArrowLeft"), "49");
    assert_eq!(stepped_slider_value("PageUp"), "60");
    assert_eq!(stepped_slider_value("PageDown"), "40");
    assert_eq!(stepped_slider_value("Home"), "0");
    assert_eq!(stepped_slider_value("End"), "100");
}

pub fn native_text_input_focus_type_and_edit() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 160px; height: 28px; }
#other { width: 40px; height: 28px; }
</style></head><body><input id="f"></input><div id="other"></div></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 300, 200);
    let f = node_index(&world, entity, "#f");

    // Click focuses the input.
    pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
    assert_eq!(
        canvas(&world, entity).focused_node,
        Some(f),
        "clicking the input should focus it"
    );

    // Typing inserts characters and advances the caret.
    type_frame(&mut world, [20.0, 14.0], "hi");
    assert_eq!(
        canvas(&world, entity).direct_text_content(&world, f).as_deref(),
        Some("hi")
    );
    assert_eq!(canvas(&world, entity).selection(&world).caret(), 2);

    // Backspace deletes before the caret.
    key_frame(&mut world, [20.0, 14.0], &["Backspace"]);
    assert_eq!(
        canvas(&world, entity).direct_text_content(&world, f).as_deref(),
        Some("h")
    );
    assert_eq!(canvas(&world, entity).selection(&world).caret(), 1);

    // Home moves the caret to the start without changing text.
    key_frame(&mut world, [20.0, 14.0], &["Home"]);
    assert_eq!(canvas(&world, entity).selection(&world).caret(), 0);
    assert_eq!(
        canvas(&world, entity).direct_text_content(&world, f).as_deref(),
        Some("h")
    );

    // Clicking a non-focusable area blurs the input.
    pointer_frame(&mut world, [180.0, 14.0], &["LeftButton"]);
    assert_eq!(
        canvas(&world, entity).focused_node,
        None,
        "clicking outside the input on non-focusable body blurs its focus"
    );
}

pub fn native_button_click_still_dispatches_click_event() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#b { width: 96px; height: 32px; }
</style></head><body><button id="b">Go</button></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let b = node_index(&world, entity, "#b");

    pointer_frame(&mut world, [40.0, 16.0], &["LeftButton"]);
    pointer_frame(&mut world, [40.0, 16.0], &[]);
    let clicked = world
        .resource::<acacia_events::EngineEventQueue>()
        .ui_actions()
        .iter()
        .any(|record| record.event.what() == (UIEventId::Click, UIEventPhase::End) && record.node == b);
    assert!(
        clicked,
        "a native button click should publish a Click action"
    );
}

/// Focus a `0..100` slider by clicking the track centre (which seats the value
/// at 50), press `key`, and return the resulting canonical `value` attribute.
pub(crate) fn stepped_slider_value(key: &str) -> String {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#s { width: 100px; height: 10px; margin: 0; }
</style></head><body><input id="s" type="range" min="0" max="100"></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let s = node_index(&world, entity, "#s");

    pointer_frame(&mut world, [50.0, 5.0], &["LeftButton"]);
    key_frame(&mut world, [50.0, 5.0], &[key]);
    canvas(&world, entity)
        .value_at(&world, s, "value")
        .expect("stepping should write a value")
}
