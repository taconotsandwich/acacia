// -----------------------------------------------------------------------
// Direct-pointer tap, touch-action, and press takeover.
//
// A finger is not a mouse: a contact within slop taps on release, while a
// contact that travels past slop or opens a pinch takes over its pointer press
// (emitting `pointercancel`) and drives touch scrolling along permitted axes
// without emitting pan/pinch DOM events.
// -----------------------------------------------------------------------

/// The elements this frame completed a click on with a pointer of `pointer`,
/// in order. A click by touch is a tap; one by mouse is not.
fn frame_clicks(world: &World, pointer: UIPointerType) -> Vec<Entity> {
    world
        .resource::<acacia_events::EngineEventQueue>()
        .current_frame_ui_actions()
        .iter()
        .filter(|record| record.event.what() == (UIEventId::Click, UIEventPhase::End))
        .filter(|record| {
            matches!(
                record.event.payload.data(),
                Ok(UIActionPayloadData::Pointer(facts)) if facts.pointer_type == pointer
            )
        })
        .map(|record| record.node)
        .collect()
}

#[test]
fn a_contact_that_lifts_where_it_landed_taps() {
    let (mut world, entity) = gesture_canvas("", "");
    let surface = node_index(&world, entity, "#surface");

    drive_contacts(&mut world, &[(1, [120.0, 120.0], true)]);
    route_frame(&mut world);
    drive_contacts(&mut world, &[(1, [122.0, 121.0], false)]);
    route_frame(&mut world);

    assert_eq!(
        frame_clicks(&world, UIPointerType::Touch),
        vec![surface],
        "a contact that lifts where it landed taps the element it landed on"
    );
    assert!(
        frame_clicks(&world, UIPointerType::Mouse).is_empty(),
        "a direct pointer taps; only an indirect one clicks"
    );
}

#[test]
fn a_mouse_click_is_never_reported_as_a_tap() {
    let (mut world, _entity) = gesture_canvas("", "");

    drive_window_pointer(&mut world, [120.0, 120.0], &["LeftButton"]);
    route_frame(&mut world);
    drive_window_pointer(&mut world, [120.0, 120.0], &[]);
    route_frame(&mut world);

    assert!(
        !frame_clicks(&world, UIPointerType::Mouse).is_empty()
            && frame_clicks(&world, UIPointerType::Touch).is_empty(),
        "an indirect pointer completes a click, not a tap, got {:?}",
        frame_kinds(&world)
    );
}

#[test]
fn a_tap_flips_a_native_toggle_the_way_a_click_does() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#t { width: 20px; height: 20px; }
</style></head><body><input id="t" type="checkbox" command="--confirm"></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let toggle = node_index(&world, entity, "#t");

    drive_contacts(&mut world, &[(1, [10.0, 10.0], true)]);
    route_frame(&mut world);
    drive_contacts(&mut world, &[(1, [10.0, 10.0], false)]);
    route_frame(&mut world);

    let kinds = frame_kinds(&world);
    assert!(
        kinds.contains(&(UIEventId::Command, UIEventPhase::End)),
        "a tap publishes the authored command a click would, got {kinds:?}"
    );
    assert_eq!(
        canvas(&world, entity).value_at(&world, toggle, "checked").as_deref(),
        Some("true"),
        "a tap flips the toggle a click would flip"
    );
}

#[test]
fn a_tap_that_lifts_elsewhere_on_the_control_it_pressed_still_taps() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#b { position: absolute; left: 0; top: 0; width: 40px; height: 20px; }
#label { position: absolute; left: 0; top: 0; width: 10px; height: 10px; }
</style></head><body><div id="b" command="--confirm"><div id="label"></div></div></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let label = node_index(&world, entity, "#label");

    drive_contacts(&mut world, &[(1, [8.0, 8.0], true)]);
    route_frame(&mut world);
    drive_contacts(&mut world, &[(1, [14.0, 12.0], false)]);
    route_frame(&mut world);

    let kinds = frame_kinds(&world);
    assert!(
        kinds.contains(&(UIEventId::Command, UIEventPhase::End)),
        "a finger that lifts inside the control it pressed taps it, got {kinds:?}"
    );
    assert_eq!(
        frame_clicks(&world, UIPointerType::Touch),
        vec![label],
        "the tap names the element it landed on"
    );
}

#[test]
fn a_tap_that_lifts_outside_the_control_it_pressed_does_not_tap() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#b { position: absolute; left: 0; top: 0; width: 10px; height: 10px; }
</style></head><body><div id="b" command="--confirm"></div></body></html>"#;
    let (mut world, _entity) = input_canvas(doc, 200, 200);

    drive_contacts(&mut world, &[(1, [8.0, 8.0], true)]);
    route_frame(&mut world);
    drive_contacts(&mut world, &[(1, [14.0, 12.0], false)]);
    route_frame(&mut world);

    let kinds = frame_kinds(&world);
    assert!(
        frame_clicks(&world, UIPointerType::Touch).is_empty()
            && !kinds.contains(&(UIEventId::Command, UIEventPhase::End)),
        "a finger that lifts off the control it pressed does not tap it, got {kinds:?}"
    );
}

#[test]
fn a_contact_that_travels_cancels_press_and_never_taps() {
    let (mut world, _entity) = gesture_canvas("", "");

    drive_contacts(&mut world, &[(1, [120.0, 20.0], true)]);
    route_frame(&mut world);
    drive_contacts(&mut world, &[(1, [120.0, 60.0], true)]);
    route_frame(&mut world);

    let kinds = frame_kinds(&world);
    assert!(
        kinds.contains(&(UIEventId::Press, UIEventPhase::Cancel)),
        "crossing pan slop cancels the active pointer press, got {kinds:?}"
    );

    drive_contacts(&mut world, &[(1, [120.0, 100.0], true)]);
    route_frame(&mut world);
    drive_contacts(&mut world, &[(1, [120.0, 100.0], false)]);
    route_frame(&mut world);
    let kinds = frame_kinds(&world);
    assert!(
        frame_clicks(&world, UIPointerType::Touch).is_empty(),
        "a contact that panned is spent: its release is not a tap, got {kinds:?}"
    );
}

#[test]
fn an_element_that_permits_no_gesture_never_cancels_press_for_pan() {
    let kinds = drag_cancels_press("touch-action: none;", "", [120.0, 20.0], [120.0, 100.0]);
    assert!(
        !kinds.contains(&(UIEventId::Press, UIEventPhase::Cancel)),
        "`touch-action: none` refuses the pan, got {kinds:?}"
    );
}

#[test]
fn a_pan_is_confined_to_the_axis_the_element_permits() {
    crate::test_support::a_pan_is_confined_to_the_axis_the_element_permits();
}

#[test]
fn touch_action_is_the_intersection_up_the_tree() {
    let across = drag_cancels_press("touch-action: pan-x;", "", [40.0, 40.0], [140.0, 40.0]);
    assert!(
        across.contains(&(UIEventId::Press, UIEventPhase::Cancel)),
        "the axis the ancestor permits starts a pan and cancels the press, got {across:?}"
    );
    let down = drag_cancels_press("touch-action: pan-x;", "", [40.0, 40.0], [40.0, 140.0]);
    assert!(
        !down.contains(&(UIEventId::Press, UIEventPhase::Cancel)),
        "a child cannot re-permit the axis its ancestor forbade, got {down:?}"
    );
}

#[test]
fn two_contacts_that_spread_cancel_press_when_pinch_permitted_and_do_not_when_forbidden() {
    let (mut world, _entity) = gesture_canvas("", "");
    drive_contacts(
        &mut world,
        &[(1, [40.0, 40.0], true), (2, [120.0, 120.0], true)],
    );
    route_frame(&mut world);
    drive_contacts(
        &mut world,
        &[(1, [20.0, 20.0], true), (2, [140.0, 140.0], true)],
    );
    route_frame(&mut world);
    let kinds = frame_kinds(&world);
    assert!(
        kinds.contains(&(UIEventId::Press, UIEventPhase::Cancel)),
        "a permitted pinch takes over and cancels active presses, got {kinds:?}"
    );

    let (mut world, _entity) = gesture_canvas("touch-action: none;", "");
    drive_contacts(
        &mut world,
        &[(1, [40.0, 40.0], true), (2, [120.0, 120.0], true)],
    );
    route_frame(&mut world);
    drive_contacts(
        &mut world,
        &[(1, [20.0, 20.0], true), (2, [140.0, 140.0], true)],
    );
    route_frame(&mut world);
    let kinds = frame_kinds(&world);
    assert!(
        !kinds.contains(&(UIEventId::Press, UIEventPhase::Cancel)),
        "an element with touch-action: none is never taken over by pinch, got {kinds:?}"
    );
}

#[test]
fn a_native_slider_owns_the_drag_a_finger_starts_on_it() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#s { width: 100px; height: 10px; margin: 0; }
</style></head><body><input id="s" type="range"></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let slider = node_index(&world, entity, "#s");

    drive_contacts(&mut world, &[(1, [10.0, 5.0], true)]);
    route_frame(&mut world);
    // The 20px thumb's centre travels 10..90, so x = 82 is 90% of it.
    drive_contacts(&mut world, &[(1, [82.0, 5.0], true)]);
    route_frame(&mut world);

    let kinds = frame_kinds(&world);
    assert!(
        !kinds.contains(&(UIEventId::Press, UIEventPhase::Cancel)),
        "the UA sheet gives a slider `touch-action: none`, so its drag is not cancelled by pan, got {kinds:?}"
    );
    let value: f32 = canvas(&world, entity)
        .value_at(&world, slider, "value")
        .expect("the drag writes the slider's value")
        .parse()
        .unwrap();
    assert!(
        (value - 90.0).abs() < 1e-3,
        "the finger drags the slider itself, got {value}"
    );
}
