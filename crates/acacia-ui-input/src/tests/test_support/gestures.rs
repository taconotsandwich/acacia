/// Route one frame of whatever the window is holding, publishing into an action
/// frame of its own so a test reads exactly what this frame decided.
pub fn route_frame(world: &mut World) {
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
    step_ui_input(world);
}

#[cfg(test)]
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

#[cfg(test)]
pub(crate) fn drag_cancels_press(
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
    let doc = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; }
#scroller { width: 160px; height: 160px; overflow: scroll; touch-action: pan-y; }
#content { width: 400px; height: 400px; }
</style></head><body><div id="scroller"><div id="content"></div></div></body></html>"#;
    let (mut world, entity) = input_canvas(doc, 200, 200);
    let scroller = node_index(&world, entity, "#scroller");

    drive_contacts(&mut world, &[(1, [100.0, 120.0], true)]);
    route_frame(&mut world);
    drive_contacts(&mut world, &[(1, [60.0, 80.0], true)]);
    route_frame(&mut world);
    drive_contacts(&mut world, &[(1, [20.0, 40.0], true)]);
    route_frame(&mut world);

    let offset = canvas(&world, entity)
        .view()
        .live_node(scroller)
        .unwrap()
        .state()
        .scroll_offset;
    assert_eq!(offset[0], 0.0, "`touch-action: pan-y` scrolls nothing horizontally");
    assert!(
        offset[1] > 0.0,
        "`touch-action: pan-y` scrolls along the permitted vertical axis, got {offset:?}"
    );
}
