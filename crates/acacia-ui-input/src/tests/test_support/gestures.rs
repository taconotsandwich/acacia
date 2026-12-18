/// Route one frame of whatever the window is holding, publishing into an action
/// frame of its own so a test reads exactly what this frame decided.
pub fn route_frame(world: &mut World) {
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    step_ui_input(world);
}

pub(crate) fn gesture_canvas(surface_css: &str, inner_css: &str) -> (World, acacia_core::Entity) {
    let doc = format!(
        r#"<!DOCTYPE html><html><head><style>
html, body {{ margin: 0; padding: 0; width: 100%; height: 100%; position: relative; }}
#surface {{ position: absolute; left: 0; top: 0; width: 160px; height: 160px; {surface_css} }}
#inner {{ position: absolute; left: 0; top: 0; width: 80px; height: 80px; {inner_css} }}
</style></head><body><div id="surface"><div id="inner"></div></div></body></html>"#
    );
    input_canvas(&doc, 200, 200)
}

pub(crate) fn drive_contacts(world: &mut World, contacts: &[(u64, [f32; 2], bool)]) {
    let frames = world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    for &(slot, position, touching) in contacts {
        let pointer = acacia_window::PointerId(slot);
        let event = |kind| acacia_window::WindowEvent {
            id: PRIMARY_WINDOW_ID,
            kind,
        };
        frames.ingest(&event(acacia_window::WindowEventKind::PointerMoved {
            pointer,
            kind: acacia_window::PointerKind::Touch,
            x: position[0],
            y: position[1],
            pressure: Some(0.5),
        }));
        frames.ingest(&event(acacia_window::WindowEventKind::PointerButton {
            pointer,
            kind: acacia_window::PointerKind::Touch,
            button: acacia_window::PointerButton::Left,
            pressed: touching,
        }));
    }
}

pub(crate) fn frame_pan(world: &World, kind: (UIEventId, UIEventPhase)) -> (u32, acacia_ui_api::UIPointerFacts) {
    let stream = world.resource::<acacia_events::EngineEventQueue>();
    let actions = stream.current_frame_ui_actions();
    let record = actions
        .iter()
        .find(|record| record.event.what() == kind)
        .unwrap_or_else(|| panic!("{kind:?} should be published, got {:?}", frame_kinds(world)));
    match record.event.payload.data() {
        Ok(UIActionPayloadData::Pointer(facts)) => (record.node, facts),
        other => panic!("a pan action must carry pointer facts, got {other:?}"),
    }
}

#[cfg(test)]
pub(crate) fn drag_starts_pan(
    surface_css: &str,
    inner_css: &str,
    from: [f32; 2],
    to: [f32; 2],
) -> Vec<(UIEventId, UIEventPhase)> {
    let (mut world, _entity) = gesture_canvas(surface_css, inner_css);
    drive_contacts(&mut world, &[(1, from, true)]);
    route_frame(&mut world);
    drive_contacts(&mut world, &[(1, to, true)]);
    route_frame(&mut world);
    frame_kinds(&world)
}

pub fn a_pan_is_confined_to_the_axis_the_element_permits() {
    let (mut world, _entity) = gesture_canvas("touch-action: pan-y;", "");

    drive_contacts(&mut world, &[(1, [100.0, 20.0], true)]);
    route_frame(&mut world);
    drive_contacts(&mut world, &[(1, [140.0, 60.0], true)]);
    route_frame(&mut world);
    let kinds = frame_kinds(&world);
    assert!(
        kinds.contains(&(UIEventId::Pan, UIEventPhase::Start)),
        "travel along the permitted axis starts the pan, got {kinds:?}"
    );

    drive_contacts(&mut world, &[(1, [100.0, 100.0], true)]);
    route_frame(&mut world);
    let (_node, moved) = frame_pan(&world, (UIEventId::Pan, UIEventPhase::Update));
    assert_eq!(
        [moved.delta_x, moved.delta_y],
        [0.0, 40.0],
        "`touch-action: pan-y` reports no horizontal movement"
    );
}
