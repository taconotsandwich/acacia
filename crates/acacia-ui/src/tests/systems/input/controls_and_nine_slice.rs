#[test]
pub(in crate::systems) fn native_slider_click_on_track_sets_value() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#s { width: 100px; height: 10px; }
</style></head><body><slider id="s"></slider></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let s = node_index(&world, entity, "#s");

    pointer_frame(&mut world, [75.0, 5.0], &["LeftButton"]);
    let value: f32 = canvas(&world, entity)
        .value_at(s, "value")
        .expect("value written")
        .parse()
        .unwrap();
    assert!(
        (value - 0.75).abs() < 1e-3,
        "click at 75% of the track should set value ~0.75, got {value}"
    );
}

#[test]
fn native_slider_secondary_buttons_do_not_change_the_value() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#s { width: 100px; height: 10px; }
</style></head><body><slider id="s" value="0.5"></slider></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let slider = node_index(&world, entity, "#s");
    for button in ["RightButton", "MiddleButton"] {
        pointer_frame(&mut world, [75.0, 5.0], &[button]);
        pointer_frame(&mut world, [95.0, 5.0], &[button]);
        pointer_frame(&mut world, [95.0, 5.0], &[]);
        assert_eq!(
            canvas(&world, entity).value_at(slider, "value"),
            Some("0.5")
        );
    }
    pointer_frame(&mut world, [75.0, 5.0], &["LeftButton"]);
    assert_eq!(
        canvas(&world, entity).value_at(slider, "value"),
        Some("0.75")
    );
    pointer_frame(&mut world, [75.0, 5.0], &["LeftButton", "RightButton"]);
    pointer_frame(&mut world, [75.0, 5.0], &["RightButton"]);
    pointer_frame(&mut world, [95.0, 5.0], &["RightButton"]);
    assert_eq!(
        canvas(&world, entity).value_at(slider, "value"),
        Some("0.75")
    );
}

#[test]
fn native_slider_drag_clamps_to_range() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#s { width: 100px; height: 10px; }
</style></head><body><slider id="s" min="10" max="20"></slider></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let s = node_index(&world, entity, "#s");

    // Press inside the track at 50%...
    pointer_frame(&mut world, [50.0, 5.0], &["LeftButton"]);
    let mid: f32 = canvas(&world, entity)
        .value_at(s, "value")
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        (mid - 15.0).abs() < 1e-3,
        "midpoint should be 15, got {mid}"
    );

    // ...then drag far past the right edge while held: value clamps to max.
    pointer_frame(&mut world, [500.0, 5.0], &["LeftButton"]);
    let clamped: f32 = canvas(&world, entity)
        .value_at(s, "value")
        .unwrap()
        .parse()
        .unwrap();
    assert!(
        (clamped - 20.0).abs() < 1e-3,
        "dragging past the end should clamp to max 20, got {clamped}"
    );
}

/// A held slider follows its pointer on the press and on every move, as
/// Slint's follows its touch area's press and `moved`. A pointer that rests
/// leaves a value written meanwhile alone, so a held slider and whatever
/// writes its value do not take turns at it every frame.
#[test]
fn native_slider_held_still_keeps_a_value_written_meanwhile() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#s { width: 100px; height: 10px; }
</style></head><body><slider id="s"></slider></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let s = node_index(&world, entity, "#s");
    pointer_frame(&mut world, [75.0, 5.0], &["LeftButton"]);
    assert_eq!(canvas(&world, entity).value_at(s, "value"), Some("0.75"));

    acacia_ui_mount::systems::controls::set_control_value(
        world
            .resource_mut::<UiDocumentStore>()
            .get_mut(entity)
            .unwrap(),
        s,
        0.25,
    );
    assert_eq!(canvas(&world, entity).value_at(s, "value"), Some("0.25"));
    pointer_frame(&mut world, [75.0, 5.0], &["LeftButton"]);
    assert_eq!(
        canvas(&world, entity).value_at(s, "value"),
        Some("0.25"),
        "a pointer at rest moves nothing"
    );
    pointer_frame(&mut world, [95.0, 5.0], &["LeftButton"]);
    assert_eq!(canvas(&world, entity).value_at(s, "value"), Some("0.95"));
}

#[test]
fn native_slider_pointer_write_stays_finite_for_extreme_f32_endpoints() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#s { width: 100px; height: 10px; }
</style></head><body><slider id="s" min="-3.4e38" max="3.4e38"></slider></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let slider = node_index(&world, entity, "#s");

    pointer_frame(&mut world, [25.0, 5.0], &["LeftButton"]);

    let value: f32 = canvas(&world, entity)
        .value_at(slider, "value")
        .expect("pointer interaction should write a slider value")
        .parse()
        .unwrap();
    assert!(
        value.is_finite(),
        "extreme finite endpoints must produce a finite value"
    );
    assert!(
        value < 0.0,
        "a quarter-track pointer should remain within the negative half"
    );
}

/// Focus a `0..100` slider by clicking the track centre (which seats the value
/// at 50), press `key`, and return the resulting canonical `value` attribute.
fn stepped_slider_value(key: &str) -> String {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#s { width: 100px; height: 10px; }
</style></head><body><slider id="s" min="0" max="100"></slider></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let s = node_index(&world, entity, "#s");

    pointer_frame(&mut world, [50.0, 5.0], &["LeftButton"]);
    key_frame(&mut world, [50.0, 5.0], &[key]);
    let value = canvas(&world, entity)
        .value_at(s, "value")
        .expect("stepping should write a value")
        .to_owned();
    value.to_string()
}

#[test]
pub(in crate::systems) fn native_slider_keys_step_the_value() {
    assert_eq!(stepped_slider_value("ArrowUp"), "51");
    assert_eq!(stepped_slider_value("ArrowRight"), "51");
    assert_eq!(stepped_slider_value("ArrowDown"), "49");
    assert_eq!(stepped_slider_value("ArrowLeft"), "49");
    assert_eq!(stepped_slider_value("PageUp"), "60");
    assert_eq!(stepped_slider_value("PageDown"), "40");
    assert_eq!(stepped_slider_value("Home"), "0");
    assert_eq!(stepped_slider_value("End"), "100");
}

#[test]
fn native_slider_click_focuses_and_click_elsewhere_keeps_it() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#s { width: 100px; height: 10px; }
#other { width: 40px; height: 10px; }
</style></head><body><slider id="s"></slider><panel id="other"></panel></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let s = node_index(&world, entity, "#s");

    pointer_frame(&mut world, [50.0, 5.0], &["LeftButton"]);
    assert_eq!(
        canvas(&world, entity).focused_node,
        Some(s),
        "clicking the slider should focus it"
    );
    pointer_frame(&mut world, [50.0, 5.0], &[]);

    // A press on what takes no focus leaves it where it was, as Slint's does.
    pointer_frame(&mut world, [120.0, 5.0], &["LeftButton"]);
    assert_eq!(
        canvas(&world, entity).focused_node,
        Some(s),
        "clicking outside the slider should keep its focus"
    );
}

#[test]
fn native_slider_focus_does_not_request_window_text_input() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#s { width: 100px; height: 10px; }
</style></head><body><slider id="s"></slider></body></html>"#;
    let (mut world, _entity) = input_canvas(doc, 200, 200);

    pointer_frame(&mut world, [50.0, 5.0], &["LeftButton"]);
    let requested = world
        .resource::<acacia_window::WindowCommands>()
        .queue
        .iter()
        .any(|command| {
            matches!(
                command,
                acacia_window::WindowCommand::SetTextInputEnabled { enabled: true, .. }
            )
        });
    assert!(
        !requested,
        "focusing a slider must not request window text input"
    );
}

#[test]
pub(in crate::systems) fn native_text_input_focus_type_and_edit() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 160px; height: 28px; }
#other { width: 40px; height: 28px; }
</style></head><body><input id="f"></input><panel id="other"></panel></body></html>"#;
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
        canvas(&world, entity).direct_text_content(f).as_deref(),
        Some("hi")
    );
    assert_eq!(canvas(&world, entity).selection().caret(), 2);

    // Backspace deletes before the caret.
    key_frame(&mut world, [20.0, 14.0], &["Backspace"]);
    assert_eq!(
        canvas(&world, entity).direct_text_content(f).as_deref(),
        Some("h")
    );
    assert_eq!(canvas(&world, entity).selection().caret(), 1);

    // Home moves the caret to the start without changing text.
    key_frame(&mut world, [20.0, 14.0], &["Home"]);
    assert_eq!(canvas(&world, entity).selection().caret(), 0);
    assert_eq!(
        canvas(&world, entity).direct_text_content(f).as_deref(),
        Some("h")
    );

    // Clicking on what takes no focus keeps the input's.
    pointer_frame(&mut world, [180.0, 14.0], &["LeftButton"]);
    assert_eq!(
        canvas(&world, entity).focused_node,
        Some(f),
        "clicking outside the input should keep its focus"
    );
}

#[test]
fn focused_input_blurs_without_mutation_when_it_becomes_disabled() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 160px; height: 28px; }
</style></head><body><input id="f">seed</input></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 300, 200);
    let input = node_index(&world, entity, "#f");
    let initial_text = canvas(&world, entity).direct_text_content(input);
    pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
    assert_eq!(canvas(&world, entity).focused_node, Some(input));

    world
        .resource_mut::<UiDocumentStore>()
        .get_mut(entity)
        .unwrap()
        .set_value_at(input, "disabled", "true");
    type_frame(&mut world, [20.0, 14.0], "x");

    let state = canvas(&world, entity);
    assert_eq!(state.focused_node, None);
    assert_eq!(state.selection().caret(), 0);
    assert_eq!(state.direct_text_content(input), initial_text);
}

#[test]
fn native_focus_requests_window_text_input() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 160px; height: 28px; }
</style></head><body><input id="f"></input></body></html>"#;
    let (mut world, _entity) = input_canvas(doc, 300, 200);

    pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
    let enabled = world
        .resource::<acacia_window::WindowCommands>()
        .queue
        .iter()
        .any(|command| {
            matches!(
                command,
                acacia_window::WindowCommand::SetTextInputEnabled { enabled: true, .. }
            )
        });
    assert!(
        enabled,
        "focusing a text input should request window text input"
    );
}

#[test]
pub(in crate::systems) fn native_button_click_still_dispatches_click_event() {
    let doc = r#"<html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#b { width: 96px; height: 32px; }
</style></head><body><button id="b">Go</button></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let b = node_index(&world, entity, "#b");

    pointer_frame(&mut world, [40.0, 16.0], &["LeftButton"]);
    pointer_frame(&mut world, [40.0, 16.0], &[]);
    let clicked = world
        .resource::<UiActionStream>()
        .iter()
        .any(|record| record.event.what() == (UiEventId::Click, UiEventPhase::End) && record.node == b);
    assert!(
        clicked,
        "a native button click should publish a Click action"
    );
}
