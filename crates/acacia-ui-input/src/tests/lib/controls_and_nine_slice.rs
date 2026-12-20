#[test]
pub(crate) fn native_slider_click_on_track_sets_value() {
    crate::test_support::native_slider_click_on_track_sets_value();
}

#[test]
fn native_slider_secondary_buttons_do_not_change_the_value() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#s { width: 100px; height: 10px; margin: 0; }
</style></head><body><input id="s" type="range" value="50"></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let slider = node_index(&world, entity, "#s");
    for button in ["RightButton", "MiddleButton"] {
        pointer_frame(&mut world, [75.0, 5.0], &[button]);
        pointer_frame(&mut world, [95.0, 5.0], &[button]);
        pointer_frame(&mut world, [95.0, 5.0], &[]);
        assert_eq!(
            canvas(&world, entity).value_at(slider, "value"),
            Some("50")
        );
    }
    pointer_frame(&mut world, [70.0, 5.0], &["LeftButton"]);
    assert_eq!(
        canvas(&world, entity).value_at(slider, "value"),
        Some("75")
    );
    pointer_frame(&mut world, [70.0, 5.0], &["LeftButton", "RightButton"]);
    pointer_frame(&mut world, [70.0, 5.0], &["RightButton"]);
    pointer_frame(&mut world, [95.0, 5.0], &["RightButton"]);
    assert_eq!(
        canvas(&world, entity).value_at(slider, "value"),
        Some("75")
    );
}

#[test]
fn native_slider_drag_clamps_to_range() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#s { width: 100px; height: 10px; margin: 0; }
</style></head><body><input id="s" type="range" min="10" max="20"></body></html>"#;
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
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#s { width: 100px; height: 10px; margin: 0; }
</style></head><body><input id="s" type="range"></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let s = node_index(&world, entity, "#s");
    pointer_frame(&mut world, [70.0, 5.0], &["LeftButton"]);
    assert_eq!(canvas(&world, entity).value_at(s, "value"), Some("75"));

    acacia_ui_mount::systems::controls::set_control_value(
        world
            .resource_mut::<UIDocumentStore>()
            .get_mut(entity)
            .unwrap(),
        s,
        25.0,
    );
    assert_eq!(canvas(&world, entity).value_at(s, "value"), Some("25"));
    pointer_frame(&mut world, [70.0, 5.0], &["LeftButton"]);
    assert_eq!(
        canvas(&world, entity).value_at(s, "value"),
        Some("25"),
        "a pointer at rest moves nothing"
    );
    pointer_frame(&mut world, [86.0, 5.0], &["LeftButton"]);
    assert_eq!(canvas(&world, entity).value_at(s, "value"), Some("95"));
}

#[test]
fn native_slider_pointer_write_stays_finite_for_extreme_f32_endpoints() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#s { width: 100px; height: 10px; margin: 0; }
</style></head><body><input id="s" type="range" min="-3.4e38" max="3.4e38"></body></html>"#;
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

#[test]
pub(crate) fn native_slider_keys_step_the_value() {
    crate::test_support::native_slider_keys_step_the_value();
}

#[test]
fn native_slider_click_focuses_and_non_focusable_click_blurs_it() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#s { width: 100px; height: 10px; margin: 0; }
#other { width: 40px; height: 10px; }
</style></head><body><input id="s" type="range"><div id="other"></div></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let s = node_index(&world, entity, "#s");

    pointer_frame(&mut world, [50.0, 5.0], &["LeftButton"]);
    assert_eq!(
        canvas(&world, entity).focused_node,
        Some(s),
        "clicking the slider should focus it"
    );
    pointer_frame(&mut world, [50.0, 5.0], &[]);

    pointer_frame(&mut world, [120.0, 5.0], &["LeftButton"]);
    assert_eq!(
        canvas(&world, entity).focused_node,
        None,
        "clicking a non-focusable panel blurs focus"
    );
}

#[test]
fn native_slider_focus_does_not_request_window_text_input() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#s { width: 100px; height: 10px; margin: 0; }
</style></head><body><input id="s" type="range"></body></html>"#;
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
pub(crate) fn native_text_input_focus_type_and_edit() {
    crate::test_support::native_text_input_focus_type_and_edit();
}

#[test]
fn focused_input_blurs_without_mutation_when_it_becomes_disabled() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 160px; height: 28px; }
</style></head><body><input id="f">seed</input></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 300, 200);
    let input = node_index(&world, entity, "#f");
    let initial_text = canvas(&world, entity).direct_text_content(input);
    pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
    assert_eq!(canvas(&world, entity).focused_node, Some(input));

    world
        .resource_mut::<UIDocumentStore>()
        .get_mut(entity)
        .unwrap()
        .live_node_mut(input)
        .unwrap()
        .set_value("disabled", "true");
    type_frame(&mut world, [20.0, 14.0], "x");

    let state = canvas(&world, entity);
    assert_eq!(state.focused_node, None);
    assert_eq!(state.selection().caret(), 0);
    assert_eq!(state.direct_text_content(input), initial_text);
}

#[test]
fn focused_input_blurs_without_mutation_when_an_ancestor_turns_inert() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#f { width: 160px; height: 28px; }
</style></head><body><div id="shelf"><input id="f">seed</input></div></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 300, 200);
    let input = node_index(&world, entity, "#f");
    let shelf = node_index(&world, entity, "#shelf");
    let initial_text = canvas(&world, entity).direct_text_content(input);
    pointer_frame(&mut world, [20.0, 14.0], &["LeftButton"]);
    assert_eq!(canvas(&world, entity).focused_node, Some(input));

    world
        .resource_mut::<UIDocumentStore>()
        .get_mut(entity)
        .unwrap()
        .live_node_mut(shelf)
        .unwrap()
        .set_value("inert", "");
    type_frame(&mut world, [20.0, 14.0], "x");

    let state = canvas(&world, entity);
    assert_eq!(state.focused_node, None);
    assert_eq!(state.direct_text_content(input), initial_text);
}

#[test]
fn native_focus_requests_window_text_input() {
    let doc = r#"<!DOCTYPE html><html><head><style>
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
pub(crate) fn native_button_click_still_dispatches_click_event() {
    crate::test_support::native_button_click_still_dispatches_click_event();
}

#[test]
fn native_slider_honors_step_attribute_on_drag_and_keys() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; flex-direction: column; }
#quantized, #continuous { width: 100px; height: 10px; margin: 0; }
</style></head><body>
<input id="quantized" type="range" min="0" max="10" step="0.5" value="2">
<input id="continuous" type="range" min="0" max="100" step="any" value="50">
</body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let quantized = node_index(&world, entity, "#quantized");
    let continuous = node_index(&world, entity, "#continuous");

    // Each 20px thumb's centre travels 10..90 along its 100px track.
    pointer_frame(&mut world, [29.0, 5.0], &["LeftButton"]);
    assert_eq!(canvas(&world, entity).value_at(quantized, "value"), Some("2.5"));
    pointer_frame(&mut world, [59.0, 5.0], &["LeftButton"]);
    assert_eq!(canvas(&world, entity).value_at(quantized, "value"), Some("6"));
    pointer_frame(&mut world, [59.0, 5.0], &[]);

    key_frame(&mut world, [59.0, 5.0], &["ArrowRight"]);
    assert_eq!(canvas(&world, entity).value_at(quantized, "value"), Some("6.5"));
    key_frame(&mut world, [59.0, 5.0], &["ArrowDown"]);
    assert_eq!(canvas(&world, entity).value_at(quantized, "value"), Some("6"));
    key_frame(&mut world, [59.0, 5.0], &["PageUp"]);
    assert_eq!(canvas(&world, entity).value_at(quantized, "value"), Some("10"));
    key_frame(&mut world, [59.0, 5.0], &["PageDown"]);
    assert_eq!(canvas(&world, entity).value_at(quantized, "value"), Some("5"));

    pointer_frame(&mut world, [40.0, 15.0], &["LeftButton"]);
    assert_eq!(canvas(&world, entity).value_at(continuous, "value"), Some("37.5"));
    pointer_frame(&mut world, [40.0, 15.0], &[]);
    key_frame(&mut world, [40.0, 15.0], &["ArrowUp"]);
    assert_eq!(canvas(&world, entity).value_at(continuous, "value"), Some("38.5"));
    key_frame(&mut world, [40.0, 15.0], &["PageUp"]);
    assert_eq!(canvas(&world, entity).value_at(continuous, "value"), Some("48.5"));
}

#[test]
fn slider_thumb_part_tracks_hover_and_active_states_and_rtl_pointer_drag() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 200px; height: 100px; display: flex; flex-direction: column; }
#s { appearance: base; width: 100px; height: 22px; margin: 0; }
#s::slider-track { height: 4px; background-color: #222222; }
#s::slider-thumb { width: 12px; height: 12px; background-color: #cccccc; }
#s::slider-thumb:hover { background-color: #ffffff; }
#s::slider-thumb:active { background-color: #00ff00; }
#rtl { appearance: base; direction: rtl; width: 100px; height: 22px; margin: 0; }
#rtl::slider-track { width: 80px; height: 4px; background-color: #222222; }
</style></head><body>
<input id="s" type="range" min="0" max="100" value="50">
<input id="rtl" type="range" min="0" max="100" value="50">
</body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 100);
    let s = node_index(&world, entity, "#s");
    let rtl = node_index(&world, entity, "#rtl");
    let slot = acacia_ui_style::PseudoElement::SliderThumb;

    // Hovering track away from the thumb (value=50 -> thumb centered at x=50) does not hover the thumb.
    pointer_frame(&mut world, [10.0, 11.0], &[]);
    assert_eq!(canvas(&world, entity).parts.state(s, slot), acacia_ui_style::PseudoState::empty());

    // Hovering the thumb sets :hover on ::slider-thumb and restyles it.
    pointer_frame(&mut world, [50.0, 11.0], &[]);
    assert!(
        canvas(&world, entity)
            .parts
            .state(s, slot)
            .contains(acacia_ui_style::PseudoState::HOVER)
    );
    acacia_ui_mount::systems::style::ui_style_resolution_system(&mut world);
    let state = canvas(&world, entity);
    let hovered = state.parts.get(s, slot).unwrap();
    assert!((hovered.background_color.r - 1.0).abs() < 1e-3);
    drop(state);

    // Pressing and dragging sets :active on ::slider-thumb.
    // The 12px thumb's centre travels 6..94, so 75% of it is x = 72.
    pointer_frame(&mut world, [50.0, 11.0], &["LeftButton"]);
    pointer_frame(&mut world, [72.0, 11.0], &["LeftButton"]);
    assert_eq!(canvas(&world, entity).value_at(s, "value"), Some("75"));
    assert!(
        canvas(&world, entity)
            .parts
            .state(s, slot)
            .contains(acacia_ui_style::PseudoState::ACTIVE)
    );
    pointer_frame(&mut world, [72.0, 11.0], &[]);
    assert!(
        !canvas(&world, entity)
            .parts
            .state(s, slot)
            .contains(acacia_ui_style::PseudoState::ACTIVE)
    );

    // RTL slider with an 80px centered track (x in [10, 90]) and a 12px
    // thumb whose centre travels 84..16: x=33 is 75% of it from the right.
    pointer_frame(&mut world, [33.0, 33.0], &["LeftButton"]);
    assert_eq!(canvas(&world, entity).value_at(rtl, "value"), Some("75"));
    pointer_frame(&mut world, [33.0, 33.0], &[]);
}
