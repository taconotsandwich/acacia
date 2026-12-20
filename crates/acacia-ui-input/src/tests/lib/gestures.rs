// -----------------------------------------------------------------------
// Tap, pan and pinch.
//
// A finger is not a mouse: the same contact may turn out to be a tap, the
// start of a pan, or one half of a pinch, and only its travel says which. These
// cover what the recognizer decides, what the authored `touch-action` lets it
// decide, and what each decision publishes.
// -----------------------------------------------------------------------

/// The elements this frame completed a click on with a pointer of `pointer`,
/// in order. A click by touch is a tap; one by mouse is not.
fn frame_clicks(world: &World, pointer: UIPointerType) -> Vec<u32> {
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

/// The node and pinch this frame's first action of `kind` reports.
fn frame_pinch(world: &World, kind: (UIEventId, UIEventPhase)) -> (u32, acacia_ui_api::UIActionPinch) {
    let stream = world.resource::<acacia_events::EngineEventQueue>();
    let actions = stream.current_frame_ui_actions();
    let record = actions
        .iter()
        .find(|record| record.event.what() == kind)
        .unwrap_or_else(|| panic!("{kind:?} should be published, got {:?}", frame_kinds(world)));
    match record.event.payload.data() {
        Ok(UIActionPayloadData::Pinch(pinch)) => (record.node, pinch),
        other => panic!("a pinch action must carry a pinch, got {other:?}"),
    }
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
        canvas(&world, entity).value_at(toggle, "checked"),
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
fn a_contact_that_travels_pans_and_never_taps() {
    let (mut world, entity) = gesture_canvas("", "");
    let surface = node_index(&world, entity, "#surface");

    drive_contacts(&mut world, &[(1, [120.0, 20.0], true)]);
    route_frame(&mut world);
    drive_contacts(&mut world, &[(1, [120.0, 60.0], true)]);
    route_frame(&mut world);

    let (node, start) = frame_pan(&world, (UIEventId::Pan, UIEventPhase::Start));
    assert_eq!(node, surface, "the pan names the element it started on");
    assert_eq!(
        [start.delta_x, start.delta_y],
        [0.0, 0.0],
        "a pan opens reporting no movement of its own"
    );

    drive_contacts(&mut world, &[(1, [120.0, 100.0], true)]);
    route_frame(&mut world);
    let (_node, moved) = frame_pan(&world, (UIEventId::Pan, UIEventPhase::Update));
    assert_eq!(
        [moved.delta_x, moved.delta_y],
        [0.0, 40.0],
        "a pan reports the frame's movement"
    );

    drive_contacts(&mut world, &[(1, [120.0, 100.0], false)]);
    route_frame(&mut world);
    let kinds = frame_kinds(&world);
    assert!(
        kinds.contains(&(UIEventId::Pan, UIEventPhase::End)),
        "lifting the contact ends the pan, got {kinds:?}"
    );
    assert!(
        frame_clicks(&world, UIPointerType::Touch).is_empty(),
        "a contact that panned is spent: its release is not a tap, got {kinds:?}"
    );
}

#[test]
fn an_element_that_permits_no_gesture_never_pans() {
    let kinds = drag_starts_pan("touch-action: none;", "", [120.0, 20.0], [120.0, 100.0]);
    assert!(
        !kinds.contains(&(UIEventId::Pan, UIEventPhase::Start)),
        "`touch-action: none` refuses the pan, got {kinds:?}"
    );
}

#[test]
fn a_pan_is_confined_to_the_axis_the_element_permits() {
    crate::test_support::a_pan_is_confined_to_the_axis_the_element_permits();
}

#[test]
fn touch_action_is_the_intersection_up_the_tree() {
    // The contact lands on the child, which authors nothing and so permits
    // everything on its own. What it may drive is what the surface above it
    // permits.
    let across = drag_starts_pan("touch-action: pan-x;", "", [40.0, 40.0], [140.0, 40.0]);
    assert!(
        across.contains(&(UIEventId::Pan, UIEventPhase::Start)),
        "the axis the ancestor permits still pans, got {across:?}"
    );
    let down = drag_starts_pan("touch-action: pan-x;", "", [40.0, 40.0], [40.0, 140.0]);
    assert!(
        !down.contains(&(UIEventId::Pan, UIEventPhase::Start)),
        "a child cannot re-permit the axis its ancestor forbade, got {down:?}"
    );
}

#[test]
fn two_contacts_that_spread_pinch_the_element_holding_both() {
    let (mut world, entity) = gesture_canvas("", "");
    let surface = node_index(&world, entity, "#surface");

    // One contact lands on the child and one on the surface, so the pair is
    // owned by the nearest element holding both.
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

    let (node, start) = frame_pinch(&world, (UIEventId::Pinch, UIEventPhase::Start));
    assert_eq!(node, surface, "the pinch names the element holding both");
    assert_eq!(
        (start.scale, start.center_x, start.center_y),
        (1.0, 80.0, 80.0),
        "a pinch opens at its own geometry, so its scale starts at one"
    );

    drive_contacts(
        &mut world,
        &[(1, [10.0, 10.0], true), (2, [150.0, 150.0], true)],
    );
    route_frame(&mut world);
    let (_node, moved) = frame_pinch(&world, (UIEventId::Pinch, UIEventPhase::Update));
    // The contacts opened 120 apart on each axis and are now 140 apart.
    assert!(
        (moved.scale - 140.0 / 120.0).abs() < 1e-3,
        "the pinch reports its separation relative to where it opened, got {}",
        moved.scale
    );

    drive_contacts(
        &mut world,
        &[(1, [10.0, 10.0], false), (2, [150.0, 150.0], true)],
    );
    route_frame(&mut world);
    let (_node, ended) = frame_pinch(&world, (UIEventId::Pinch, UIEventPhase::End));
    assert_eq!(
        ended.scale, moved.scale,
        "the end reports where the pinch left off"
    );
}

#[test]
fn a_forming_pinch_cancels_the_pan_one_of_its_contacts_started() {
    let (mut world, _entity) = gesture_canvas("", "");

    drive_contacts(&mut world, &[(1, [40.0, 80.0], true)]);
    route_frame(&mut world);
    drive_contacts(&mut world, &[(1, [40.0, 130.0], true)]);
    route_frame(&mut world);
    assert!(
        frame_kinds(&world).contains(&(UIEventId::Pan, UIEventPhase::Start)),
        "the first contact pans on its own"
    );

    // A second contact lands, and the pair spreads far enough to be a pinch.
    drive_contacts(
        &mut world,
        &[(1, [40.0, 130.0], true), (2, [120.0, 130.0], true)],
    );
    route_frame(&mut world);
    drive_contacts(
        &mut world,
        &[(1, [40.0, 130.0], true), (2, [150.0, 130.0], true)],
    );
    route_frame(&mut world);

    let kinds = frame_kinds(&world);
    let cancelled = kinds
        .iter()
        .position(|kind| *kind == (UIEventId::Pan, UIEventPhase::Cancel));
    let pinched = kinds
        .iter()
        .position(|kind| *kind == (UIEventId::Pinch, UIEventPhase::Start));
    assert!(
        matches!((cancelled, pinched), (Some(cancelled), Some(pinched)) if cancelled < pinched),
        "the pan is cancelled before the pinch it lost to opens, got {kinds:?}"
    );
}

#[test]
fn an_element_that_forbids_pinching_never_pinches() {
    let (mut world, _entity) = gesture_canvas("touch-action: pan-x pan-y;", "");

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
        !kinds.contains(&(UIEventId::Pinch, UIEventPhase::Start)),
        "an element that permits only panning is never pinched, got {kinds:?}"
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
        !kinds.contains(&(UIEventId::Pan, UIEventPhase::Start)),
        "the UA sheet gives a slider `touch-action: none`, so its drag is not a pan, got {kinds:?}"
    );
    let value: f32 = canvas(&world, entity)
        .value_at(slider, "value")
        .expect("the drag writes the slider's value")
        .parse()
        .unwrap();
    assert!(
        (value - 90.0).abs() < 1e-3,
        "the finger drags the slider itself, got {value}"
    );
}
