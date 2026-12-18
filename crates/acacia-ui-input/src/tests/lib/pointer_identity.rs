// -----------------------------------------------------------------------
// Pointer identity, device kind and pressure.
//
// A window reports one record per pointer: the cursor, each touch contact,
// each pen. Routing follows one of them and every action it publishes carries
// that pointer's own identity, kind and pressure, so a consumer can tell a
// finger from the mouse and read how hard it pressed. A contact is never
// reported as the mouse.
// -----------------------------------------------------------------------

/// One 32px square covering the top-left corner, so any pointer driven at
/// `[8, 8]` lands on it.
const POINTER_TARGET_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#target { position: absolute; left: 0; top: 0; width: 32px; height: 32px; }
</style></head><body><div id="target"></div></body></html>"#;

/// A touch contact in slot `slot`, at `position`, reporting `pressure`, with
/// its contact button held. Contacts are their own window pointers, so this is
/// what a touchscreen backend reports -- never the cursor's record.
fn drive_touch_contact(world: &mut World, slot: u64, position: [f32; 2], pressure: f32) {
    let pointer = acacia_window::PointerId(slot);
    let frames = world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.ingest(&acacia_window::WindowEvent {
        id: PRIMARY_WINDOW_ID,
        kind: acacia_window::WindowEventKind::PointerMoved {
            pointer,
            kind: acacia_window::PointerKind::Touch,
            x: position[0],
            y: position[1],
            pressure: Some(pressure),
        },
    });
    frames.ingest(&acacia_window::WindowEvent {
        id: PRIMARY_WINDOW_ID,
        kind: acacia_window::WindowEventKind::PointerButton {
            pointer,
            kind: acacia_window::PointerKind::Touch,
            button: acacia_window::PointerButton::Left,
            pressed: true,
        },
    });
}

/// The pointer facts one published action carries.
fn pointer_facts(record: &acacia_ui_mount::action_events::UIActionRecord) -> acacia_ui_api::UIPointerFacts {
    match record.event.payload.data() {
        Ok(UIActionPayloadData::Pointer(facts)) => facts,
        other => panic!("a pointer action must carry pointer facts, got {other:?}"),
    }
}

/// The node the first action of `kind` targets, and the facts it carries.
fn action_for(world: &World, kind: (UIEventId, UIEventPhase)) -> (u32, acacia_ui_api::UIPointerFacts) {
    let stream = world.resource::<acacia_events::EngineEventQueue>();
    let actions = stream.ui_actions();
    let record = actions
        .iter()
        .find(|record| record.event.what() == kind)
        .unwrap_or_else(|| panic!("{kind:?} should be published"));
    (record.node, pointer_facts(record))
}

#[test]
fn a_touch_contact_publishes_its_own_identity_kind_and_pressure() {
    let (mut world, entity) = input_canvas(POINTER_TARGET_DOC, 200, 200);
    let target = node_index(&world, entity, "#target");

    drive_touch_contact(&mut world, 3, [8.0, 8.0], 0.5);
    step_ui_input(&mut world);

    let (node, facts) = action_for(&world, (UIEventId::Press, UIEventPhase::Start));
    assert_eq!(node, target, "the contact presses the element it landed on");
    assert_eq!(
        facts.pointer,
        acacia_ui_api::UIPointerId::new(4),
        "window pointer 3 is public pointer 4: identity zero is the ABI's `no pointer`"
    );
    assert_eq!(
        facts.pointer_type,
        acacia_ui_api::UIPointerType::Touch,
        "a touch contact must not be published as the mouse"
    );
    assert_eq!(
        facts.pressure.get(),
        0.5,
        "the pressure the device reported reaches the action verbatim"
    );
}

#[test]
fn the_mouse_cursor_publishes_the_mouse_identity_and_a_full_press() {
    let (mut world, entity) = input_canvas(POINTER_TARGET_DOC, 200, 200);
    let target = node_index(&world, entity, "#target");

    drive_window_pointer(&mut world, [8.0, 8.0], &["LeftButton"]);
    step_ui_input(&mut world);

    let (node, facts) = action_for(&world, (UIEventId::Press, UIEventPhase::Start));
    assert_eq!(node, target);
    assert_eq!(
        facts.pointer,
        acacia_ui_api::UIPointerId::new(1),
        "the cursor is window pointer zero, published as pointer one"
    );
    assert_eq!(facts.pointer_type, acacia_ui_api::UIPointerType::Mouse);
    assert_eq!(
        facts.pressure.get(),
        1.0,
        "a mouse has no force sensor, so a held button is a full press"
    );
}

#[test]
fn a_hovering_mouse_reports_no_pressure() {
    let (mut world, _entity) = input_canvas(POINTER_TARGET_DOC, 200, 200);

    drive_window_pointer(&mut world, [8.0, 8.0], &[]);
    step_ui_input(&mut world);

    let (_node, facts) = action_for(&world, (UIEventId::Hover, UIEventPhase::Start));
    assert_eq!(
        facts.pressure.get(),
        0.0,
        "a cursor holding nothing presses on nothing"
    );
}

#[test]
fn the_cursor_routes_while_a_contact_is_also_down() {
    let (mut world, entity) = input_canvas(POINTER_TARGET_DOC, 200, 200);
    let target = node_index(&world, entity, "#target");

    // A contact in slot 3 rests on the target while the cursor presses it.
    // A single-pointer route follows the cursor when the window has one.
    drive_touch_contact(&mut world, 3, [8.0, 8.0], 0.5);
    {
        let frames = world.resource_mut::<acacia_window::WindowInputFrames>();
        frames.drive_pointer(PRIMARY_WINDOW_ID, [8.0, 8.0], &["LeftButton"]);
    }
    step_ui_input(&mut world);

    let (node, facts) = action_for(&world, (UIEventId::Press, UIEventPhase::Start));
    assert_eq!(node, target);
    assert_eq!(
        facts.pointer,
        acacia_ui_api::UIPointerId::new(1),
        "the cursor outranks a contact as the routed pointer"
    );
    assert_eq!(facts.pointer_type, acacia_ui_api::UIPointerType::Mouse);
}

#[test]
fn a_stationary_touch_or_pen_release_keeps_its_identity_and_activates_once() {
    use acacia_window::{PointerButton, PointerId, PointerKind, WindowEvent, WindowEventKind};
    for (kind, public_kind) in [
        (PointerKind::Touch, acacia_ui_api::UIPointerType::Touch),
        (PointerKind::Pen, acacia_ui_api::UIPointerType::Pen),
    ] {
        let doc = POINTER_TARGET_DOC.replace(
            "<div id=\"target\"></div>",
            "<button id=\"target\" command=\"--activate\"></button>",
        );
        let (mut world, canvas) = input_canvas(&doc, 200, 200);
        let target = node_index(&world, canvas, "#target");
        let pointer = PointerId(17);
        let report = |world: &mut World, event| {
            world
                .resource_mut::<acacia_window::WindowInputFrames>()
                .ingest(&WindowEvent {
                    id: PRIMARY_WINDOW_ID,
                    kind: event,
                })
        };
        report(
            &mut world,
            WindowEventKind::PointerMoved {
                pointer,
                kind,
                x: 8.0,
                y: 8.0,
                pressure: Some(0.5),
            },
        );
        report(
            &mut world,
            WindowEventKind::PointerButton {
                pointer,
                kind,
                button: PointerButton::Left,
                pressed: true,
            },
        );
        step_ui_input(&mut world);
        world
            .resource_mut::<acacia_window::WindowInputFrames>()
            .begin_frame();
        world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
        report(
            &mut world,
            WindowEventKind::PointerButton {
                pointer,
                kind,
                button: PointerButton::Left,
                pressed: false,
            },
        );
        step_ui_input(&mut world);
        let stream = world.resource::<acacia_events::EngineEventQueue>();
        let frame_actions = stream.current_frame_ui_actions();
        let up = frame_actions
            .iter()
            .filter(|record| record.event.what() == (UIEventId::Press, UIEventPhase::End))
            .collect::<Vec<_>>();
        assert_eq!(up.len(), 1);
        assert_eq!(up[0].node, target);
        let facts = pointer_facts(up[0]);
        assert_eq!(facts.pointer, acacia_ui_api::UIPointerId::new(18));
        assert_eq!(facts.pointer_type, public_kind);
        assert_eq!(
            stream
                .current_frame_ui_actions()
                .iter()
                .filter(|record| record.event.what() == (UIEventId::Command, UIEventPhase::End))
                .count(),
            1
        );
        drop(stream);
        world
            .resource_mut::<acacia_window::WindowInputFrames>()
            .begin_frame();
        world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
        step_ui_input(&mut world);
        assert!(world
            .resource::<acacia_events::EngineEventQueue>()
            .current_frame_ui_actions()
            .iter()
            .all(|record| !matches!(
                record.event.what(),
                (UIEventId::Press, UIEventPhase::End) | (UIEventId::Command, UIEventPhase::End)
            )));
    }
}

/// A button 100px wide with a label inside it, and a badge drawn over the
/// button's right end that is no part of it.
const PRESSED_BUTTON_DOC: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#target { position: absolute; left: 0; top: 0; width: 100px; height: 40px; padding: 0; border-width: 0; }
#label { position: absolute; left: 40px; top: 10px; width: 20px; height: 20px; }
#badge { position: absolute; left: 80px; top: 0; width: 20px; height: 40px; }
</style></head><body><button id="target" command="--activate"><span id="label"></span></button><div id="badge"></div></body></html>"#;

/// Press the primary button at `press`, drift to `release` holding it, and let
/// go there in an action frame of its own. Answers what the pointer was over
/// as it let go.
fn press_drift_release(
    world: &mut World,
    entity: acacia_core::Entity,
    press: [f32; 2],
    release: [f32; 2],
) -> Option<u32> {
    pointer_frame(world, press, &["LeftButton"]);
    pointer_frame(world, release, &["LeftButton"]);
    let over = canvas(world, entity).hovered_node;
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    pointer_frame(world, release, &[]);
    over
}

/// A mouse let go of over a descendant of the element it pressed clicks that
/// element: the release is still inside it.
#[test]
fn click_lands_when_release_hits_a_descendant_of_the_pressed_element() {
    let (mut world, entity) = input_canvas(PRESSED_BUTTON_DOC, 200, 100);
    let target = node_index(&world, entity, "#target");
    let label = node_index(&world, entity, "#label");
    assert_eq!(
        press_drift_release(&mut world, entity, [10.0, 20.0], [50.0, 20.0]),
        Some(label),
        "the pointer let go over the label"
    );
    assert_eq!(
        addressed(&world, (UIEventId::Click, UIEventPhase::End)),
        vec![(entity, target)],
        "the release inside the button clicks it"
    );
    assert_eq!(addressed(&world, (UIEventId::Command, UIEventPhase::End)).len(), 1);
}

/// A mouse let go of over an occluding overlay above the element it pressed
/// does not click the occluded element underneath; `pointer-events: none` on
/// the overlay lets the release hit the button beneath it instead.
#[test]
fn click_is_blocked_by_an_occluding_overlay_unless_pointer_events_none() {
    let (mut world, entity) = input_canvas(PRESSED_BUTTON_DOC, 200, 100);
    let badge = node_index(&world, entity, "#badge");
    assert_eq!(
        press_drift_release(&mut world, entity, [10.0, 20.0], [90.0, 20.0]),
        Some(badge),
        "the pointer let go over the occluding badge"
    );
    assert_eq!(
        addressed(&world, (UIEventId::Click, UIEventPhase::End)),
        Vec::new(),
        "an opaque overlay at the release point prevents a click on the button under it"
    );
    assert_eq!(addressed(&world, (UIEventId::Command, UIEventPhase::End)), Vec::new());

    // Let go of past the button's end, the press clicks nothing.
    press_drift_release(&mut world, entity, [10.0, 20.0], [150.0, 20.0]);
    assert_eq!(addressed(&world, (UIEventId::Click, UIEventPhase::End)), Vec::new());

    let pass_through_doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#target { position: absolute; left: 0; top: 0; width: 100px; height: 40px; padding: 0; border-width: 0; }
#badge { position: absolute; left: 80px; top: 0; width: 20px; height: 40px; pointer-events: none; }
</style></head><body><button id="target" command="--activate"></button><div id="badge"></div></body></html>"#;
    let (mut world, entity) = input_canvas(pass_through_doc, 200, 100);
    let target = node_index(&world, entity, "#target");
    assert_eq!(
        press_drift_release(&mut world, entity, [10.0, 20.0], [90.0, 20.0]),
        Some(target),
        "pointer-events: none lets the release hit the button underneath"
    );
    assert_eq!(
        addressed(&world, (UIEventId::Click, UIEventPhase::End)),
        vec![(entity, target)]
    );
    assert_eq!(addressed(&world, (UIEventId::Command, UIEventPhase::End)).len(), 1);
}

/// A mouse that pressed a child of a control and lets go on its control
/// resolves the click to their lowest common ancestor (the control).
#[test]
fn click_lands_on_lca_when_release_leaves_the_pressed_part_for_its_control() {
    let (mut world, entity) = input_canvas(PRESSED_BUTTON_DOC, 200, 100);
    let target = node_index(&world, entity, "#target");
    assert_eq!(
        press_drift_release(&mut world, entity, [50.0, 20.0], [20.0, 20.0]),
        Some(target),
        "the pointer let go over the button beside its label"
    );
    assert_eq!(
        addressed(&world, (UIEventId::Click, UIEventPhase::End)),
        vec![(entity, target)],
        "the release inside the button clicks the press/release LCA"
    );
    assert_eq!(addressed(&world, (UIEventId::Command, UIEventPhase::End)).len(), 1);
}

#[test]
fn click_synthesizes_on_sibling_lca_and_only_for_primary_button() {
    let sibling_doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#card { position: absolute; left: 0; top: 0; width: 120px; height: 40px; }
#left { position: absolute; left: 0; top: 0; width: 50px; height: 40px; }
#right { position: absolute; left: 60px; top: 0; width: 50px; height: 40px; }
</style></head><body>
  <div id="card" acacia-on="click"><span id="left"></span><span id="right"></span></div>
</body></html>"#;
    let (mut world, entity) = input_canvas(sibling_doc, 200, 100);
    let card = node_index(&world, entity, "#card");
    let left = node_index(&world, entity, "#left");
    let right = node_index(&world, entity, "#right");

    assert_eq!(
        press_drift_release(&mut world, entity, [20.0, 20.0], [80.0, 20.0]),
        Some(right)
    );
    assert_eq!(
        addressed(&world, (UIEventId::Click, UIEventPhase::End)),
        vec![(entity, card)],
        "pressing one child and releasing a sibling emits Click on their LCA"
    );

    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    pointer_frame(&mut world, [20.0, 20.0], &["RightButton"]);
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    pointer_frame(&mut world, [20.0, 20.0], &[]);
    assert_eq!(
        addressed(&world, (UIEventId::Press, UIEventPhase::End)),
        vec![(entity, left)],
        "secondary release still emits Press::End"
    );
    assert_eq!(
        addressed(&world, (UIEventId::Click, UIEventPhase::End)),
        Vec::new(),
        "secondary button release never synthesizes Click::End"
    );

    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    pointer_frame(&mut world, [20.0, 20.0], &["MiddleButton"]);
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    pointer_frame(&mut world, [20.0, 20.0], &[]);
    assert_eq!(
        addressed(&world, (UIEventId::Press, UIEventPhase::End)),
        vec![(entity, left)],
        "auxiliary middle release still emits Press::End"
    );
    assert_eq!(
        addressed(&world, (UIEventId::Click, UIEventPhase::End)),
        Vec::new(),
        "auxiliary middle button release never synthesizes Click::End"
    );
}

#[test]
fn click_is_blocked_by_a_floating_popup_overlay() {
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }
#target { position: absolute; left: 0; top: 0; width: 120px; height: 40px; }
#cover { position: absolute; left: 40px; top: 0; width: 60px; height: 40px; }
</style></head><body><button id="target" command="--activate"></button><div id="cover"></div></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 100);
    let cover = node_index(&world, entity, "#cover");
    let canvas_entity = entity;

    pointer_frame(&mut world, [10.0, 20.0], &["LeftButton"]);
    {
        let store = world.resource_mut::<UIDocumentStore>();
        let state = store.get_mut(canvas_entity).unwrap();
        let _ = acacia_ui_mount::systems::popup::open(
            state,
            None,
            canvas_entity,
            cover,
            acacia_ui_api::UIActionModifiers::default(),
        );
    }
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    pointer_frame(&mut world, [60.0, 20.0], &[]);

    assert_eq!(
        addressed(&world, (UIEventId::Click, UIEventPhase::End)),
        Vec::new(),
        "releasing on an open floating popup over the pressed button does not click through it"
    );
    assert_eq!(addressed(&world, (UIEventId::Command, UIEventPhase::End)), Vec::new());
}

#[test]
fn mouse_back_and_forward_buttons_reach_ui_actions_and_held_mask() {
    use acacia_ui_api::{UIPointerButton, UIPointerButtons};
    use acacia_window::{PointerButton, PointerId, PointerKind, WindowEvent, WindowEventKind};

    let ingest = |world: &mut World, kind| {
        world
            .resource_mut::<acacia_window::WindowInputFrames>()
            .ingest(&WindowEvent {
                id: PRIMARY_WINDOW_ID,
                kind,
            });
    };

    for (button, expected_button, expected_mask) in [
        (PointerButton::Back, UIPointerButton::Back, UIPointerButtons::BACK),
        (
            PointerButton::Forward,
            UIPointerButton::Forward,
            UIPointerButtons::FORWARD,
        ),
    ] {
        let (mut world, entity) = input_canvas(POINTER_TARGET_DOC, 200, 200);
        let target = node_index(&world, entity, "#target");
        world
            .resource_mut::<acacia_window::WindowInputFrames>()
            .begin_frame();
        world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
        ingest(
            &mut world,
            WindowEventKind::PointerMoved {
                pointer: PointerId::MOUSE,
                kind: PointerKind::Mouse,
                x: 8.0,
                y: 8.0,
                pressure: None,
            },
        );
        ingest(
            &mut world,
            WindowEventKind::PointerButton {
                pointer: PointerId::MOUSE,
                kind: PointerKind::Mouse,
                button,
                pressed: true,
            },
        );
        step_ui_input(&mut world);

        let (node, facts) = action_for(&world, (UIEventId::Press, UIEventPhase::Start));
        assert_eq!(node, target);
        assert_eq!(facts.button, expected_button);
        assert!(facts.buttons.contains(expected_mask));

        world
            .resource_mut::<acacia_window::WindowInputFrames>()
            .begin_frame();
        world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
        ingest(
            &mut world,
            WindowEventKind::PointerButton {
                pointer: PointerId::MOUSE,
                kind: PointerKind::Mouse,
                button,
                pressed: false,
            },
        );
        step_ui_input(&mut world);

        let (release_node, release_facts) = action_for(&world, (UIEventId::Press, UIEventPhase::End));
        assert_eq!(release_node, target);
        assert_eq!(release_facts.button, expected_button);
        assert!(!release_facts.buttons.contains(expected_mask));
    }
}
