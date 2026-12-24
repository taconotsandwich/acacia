


/// What every pointer bound on `window` is holding: the canvas it pressed on
/// and the element it is bound to there, in pointer order.
fn held_on(world: &World, window: acacia_window::WindowId) -> Vec<(acacia_core::Entity, Entity)> {
    world
        .resource::<crate::UIPointerCapture>()
        .bound_on(window)
        .map(|(_, canvas, node)| (canvas, node))
        .collect()
}

/// Two panels stacked down the canvas, one per half, so two contacts can press
/// one each at the same time.
const TWO_PANELS: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; flex-direction: column; }
#a { width: 200px; height: 50px; }
#b { width: 200px; height: 50px; }
</style></head><body><div id="a"></div><div id="b"></div></body></html>"#;

/// One window carrying two canvases that cover each other, the first returned
/// drawn over the second.
fn stacked_canvases(world_doc: &str) -> (World, acacia_core::Entity, acacia_core::Entity) {
    let (mut world, on_top, _) = two_window_input_world(world_doc, world_doc);
    let underneath = mount_routed_canvas(&mut world, world_doc, PRIMARY_WINDOW_ID, -1);
    settle_documents(&mut world);
    (world, on_top, underneath)
}

#[test]
fn an_element_a_pointer_pressed_hears_it_move_away() {
    let (mut world, canvas_entity, _) =
        two_window_input_world(&routing_doc("crosshair"), &routing_doc("crosshair"));
    let field = node_index(&world, canvas_entity, "#f");

    report_pointer(&mut world, PRIMARY_WINDOW_ID, ON_FIELD, &["LeftButton"]);
    assert_eq!(
        held_on(&world, PRIMARY_WINDOW_ID),
        vec![(canvas_entity, field)],
        "the press should bind the pointer to the field it landed on"
    );

    report_pointer(&mut world, PRIMARY_WINDOW_ID, PAST_FIELD, &["LeftButton"]);

    assert_eq!(
        addressed(&world, (UIEventId::Hover, UIEventPhase::Update)),
        vec![(canvas_entity, field)],
        "the field holding the pointer should hear it move, even off itself"
    );
}

#[test]
fn a_pointer_lets_go_of_what_it_held_when_it_lifts() {
    let (mut world, canvas_entity, _) =
        two_window_input_world(&routing_doc("crosshair"), &routing_doc("crosshair"));
    let field = node_index(&world, canvas_entity, "#f");

    report_pointer(&mut world, PRIMARY_WINDOW_ID, ON_FIELD, &["LeftButton"]);
    report_pointer(&mut world, PRIMARY_WINDOW_ID, PAST_FIELD, &[]);

    assert_eq!(
        addressed(&world, (UIEventId::Press, UIEventPhase::End)),
        vec![(canvas_entity, field)],
        "the release belongs to the field that was holding the pointer"
    );
    assert_eq!(
        addressed(&world, (UIEventId::Click, UIEventPhase::End)),
        Vec::new(),
        "a release away from the field it pressed is not a click"
    );
    assert!(
        held_on(&world, PRIMARY_WINDOW_ID).is_empty(),
        "a pointer that has lifted holds nothing"
    );
}

#[test]
fn a_press_the_canvas_on_top_took_never_reaches_the_canvas_under_it() {
    let (mut world, on_top, underneath) = stacked_canvases(&routing_doc("crosshair"));
    let field = node_index(&world, on_top, "#f");
    let under_field = node_index(&world, underneath, "#f");

    report_pointer(&mut world, PRIMARY_WINDOW_ID, ON_FIELD, &[]);
    assert_eq!(
        canvas(&world, underneath).hovered_node,
        Some(under_field),
        "an unheld pointer is over both canvases it covers"
    );

    report_pointer(&mut world, PRIMARY_WINDOW_ID, ON_FIELD, &["LeftButton"]);

    assert_eq!(
        held_on(&world, PRIMARY_WINDOW_ID),
        vec![(on_top, field)],
        "the canvas drawn on top takes the press"
    );
    assert_eq!(
        canvas(&world, on_top).focused_node,
        Some(field),
        "and seats focus in the field it landed on"
    );
    assert_eq!(
        canvas(&world, underneath).focused_node,
        None,
        "the canvas underneath is not offered a pointer another canvas holds"
    );
    assert_eq!(
        canvas(&world, underneath).hovered_node,
        None,
        "so nothing on it is under the pointer either"
    );
}

/// A window with a canvas of `front` drawn over a canvas of [`routing_doc`],
/// and the two canvases, the one on top first.
fn over_a_field(front: &str) -> (World, acacia_core::Entity, acacia_core::Entity) {
    let (mut world, on_top, _) = two_window_input_world(front, front);
    let underneath = mount_routed_canvas(&mut world, &routing_doc("crosshair"), PRIMARY_WINDOW_ID, -1);
    settle_documents(&mut world);
    (world, on_top, underneath)
}

/// A disabled field where [`routing_doc`] has its field, on a canvas that
/// takes no pointer anywhere else.
const DISABLED_FIELD: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; pointer-events: none; }
#off { width: 200px; height: 40px; pointer-events: auto; }
</style></head><body><input id="off" type="text" disabled></input></body></html>"#;

/// A box whose bar is over the top of [`routing_doc`]'s field, on a canvas that
/// takes no pointer anywhere else.
const SCROLLER_OVER_FIELD: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; pointer-events: none; }
#view { position: absolute; left: 0; top: 0; width: 100px; height: 50px; overflow: scroll; pointer-events: auto; }
#tall { width: 100px; height: 100px; }
</style></head><body><div id="view"><div id="tall"></div></div></body></html>"#;

/// On the thumb of [`SCROLLER_OVER_FIELD`]'s bar, over [`routing_doc`]'s field.
const ON_THUMB: [f32; 2] = [94.0, 12.0];

#[test]
fn a_press_on_a_disabled_control_stops_at_the_canvas_drawing_it() {
    let (mut world, on_top, underneath) = over_a_field(DISABLED_FIELD);

    report_pointer(&mut world, PRIMARY_WINDOW_ID, ON_FIELD, &["LeftButton"]);

    assert!(
        held_on(&world, PRIMARY_WINDOW_ID).is_empty(),
        "the disabled field takes the press and does nothing with it"
    );
    assert_eq!(
        canvas(&world, underneath).focused_node,
        None,
        "the field drawn under it is not offered the press"
    );
    assert_eq!(canvas(&world, on_top).focused_node, None);
}

#[test]
fn a_press_on_a_scrollbar_stops_at_the_canvas_drawing_it() {
    let (mut world, on_top, underneath) = over_a_field(SCROLLER_OVER_FIELD);
    let view = node_index(&world, on_top, "#view");

    report_pointer(&mut world, PRIMARY_WINDOW_ID, ON_THUMB, &["LeftButton"]);

    assert_eq!(
        canvas(&world, on_top).scrollbar_grab.map(|grab| grab.node),
        Some(view),
        "the press takes hold of the bar's thumb"
    );
    assert!(
        held_on(&world, PRIMARY_WINDOW_ID).is_empty(),
        "and binds no element on any canvas"
    );
    assert_eq!(
        canvas(&world, underneath).focused_node,
        None,
        "the field drawn under the bar is not offered the press"
    );
}

#[test]
fn two_contacts_hold_two_elements_at_once() {
    let (mut world, canvas_entity, _) = two_window_input_world(TWO_PANELS, TWO_PANELS);
    let top = node_index(&world, canvas_entity, "#a");
    let bottom = node_index(&world, canvas_entity, "#b");

    drive_contacts(
        &mut world,
        &[(1, [20.0, 20.0], true), (2, [20.0, 80.0], true)],
    );
    route_frame(&mut world);

    assert_eq!(
        held_on(&world, PRIMARY_WINDOW_ID),
        vec![(canvas_entity, top), (canvas_entity, bottom)],
        "each contact holds the panel it pressed, not the one the other pressed"
    );
}

#[test]
fn a_window_that_loses_focus_keeps_what_its_pointer_holds_until_it_lets_go() {
    let (mut world, canvas_entity, _) =
        two_window_input_world(&routing_doc("crosshair"), &routing_doc("crosshair"));
    let field = node_index(&world, canvas_entity, "#f");

    report_pointer(&mut world, PRIMARY_WINDOW_ID, ON_FIELD, &["LeftButton"]);
    assert_eq!(
        held_on(&world, PRIMARY_WINDOW_ID),
        vec![(canvas_entity, field)]
    );

    focus_window(&mut world, SECOND_WINDOW);
    route_frame(&mut world);
    assert_eq!(
        held_on(&world, PRIMARY_WINDOW_ID),
        vec![(canvas_entity, field)],
        "losing focus lets go of the keyboard, not of a held button"
    );

    report_pointer(&mut world, PRIMARY_WINDOW_ID, ON_FIELD, &[]);
    assert!(
        held_on(&world, PRIMARY_WINDOW_ID).is_empty(),
        "the release reaches the window that lost focus"
    );
}

#[test]
fn unmounting_a_canvas_takes_the_pointers_it_held_with_it() {
    let (mut world, on_top, underneath) = stacked_canvases(&routing_doc("crosshair"));
    let field = node_index(&world, underneath, "#f");

    report_pointer(&mut world, PRIMARY_WINDOW_ID, ON_FIELD, &["LeftButton"]);
    assert_eq!(held_on(&world, PRIMARY_WINDOW_ID).len(), 1);

    world.resource_mut::<UIDocumentStore>().remove(on_top);
    report_pointer(&mut world, PRIMARY_WINDOW_ID, ON_FIELD, &["LeftButton"]);

    assert!(
        held_on(&world, PRIMARY_WINDOW_ID).is_empty(),
        "a canvas that went away cannot still be holding a pointer"
    );
    assert_eq!(
        canvas(&world, underneath).hovered_node,
        Some(field),
        "the hold is let go before the frame is routed, so the canvas left \
         under the pointer is offered it in that same frame"
    );
}

// The travel that arrives in the same frame as a release was made with the
// button still down, so what holds the pointer follows it to where it let go
// before the release ends the hold -- as Slint, which hears every move before
// the release, does.

#[test]
fn the_element_holding_a_pointer_hears_the_travel_its_release_arrives_with() {
    let (mut world, canvas_entity, _) =
        two_window_input_world(&routing_doc("crosshair"), &routing_doc("crosshair"));
    let field = node_index(&world, canvas_entity, "#f");

    report_pointer(&mut world, PRIMARY_WINDOW_ID, ON_FIELD, &["LeftButton"]);
    // One frame carries the last travel and the release.
    report_pointer(&mut world, PRIMARY_WINDOW_ID, PAST_FIELD, &[]);

    assert_eq!(
        addressed(&world, (UIEventId::Hover, UIEventPhase::Update)),
        vec![(canvas_entity, field)],
        "the travel belongs to the field still holding the pointer"
    );
    let stream = world.resource::<acacia_events::EngineEventQueue>();
    let actions = stream.current_frame_ui_actions();
    let index_of = |kind| {
        actions
            .iter()
            .position(|record| record.event.what() == kind)
            .unwrap_or_else(|| panic!("{kind:?} should be published"))
    };
    let travel = pointer_facts(&actions[index_of((UIEventId::Hover, UIEventPhase::Update))]);
    assert!(
        travel
            .buttons
            .contains(acacia_ui_api::UIPointerButtons::PRIMARY),
        "the travel is made holding the button"
    );
    assert_eq!(
        [travel.delta_x, travel.delta_y],
        [0.0, PAST_FIELD[1] - ON_FIELD[1]]
    );
    assert!(
        index_of((UIEventId::Hover, UIEventPhase::Update)) < index_of((UIEventId::Press, UIEventPhase::End)),
        "the field hears the travel before it hears the release"
    );
}

/// A 100px slider across the top of the canvas, at half its range. Its 20px
/// thumb's centre travels 10..90, so a value `v` sits at x = 10 + 0.8 * v.
const HALF_SLIDER: &str = r#"<!DOCTYPE html><html><head><style>
html, body { margin: 0; padding: 0; width: 100%; height: 100%; display: flex; }
#s { width: 100px; height: 10px; margin: 0; }
</style></head><body><input id="s" type="range" value="50"></body></html>"#;

fn slider_value(world: &World, entity: acacia_core::Entity, slider: Entity) -> f32 {
    canvas(world, entity)
        .value_at(world, slider, "value")
        .expect("value written")
        .parse()
        .unwrap()
}

#[test]
fn a_held_slider_lands_where_the_release_happened() {
    let (mut world, entity) = input_canvas(HALF_SLIDER, 200, 200);
    let slider = node_index(&world, entity, "#s");

    pointer_frame(&mut world, [50.0, 5.0], &["LeftButton"]);
    // A fast burst of moves and then the release, all in one frame.
    pointer_frame(&mut world, [82.0, 5.0], &[]);

    let value = slider_value(&world, entity, slider);
    assert!(
        (value - 90.0).abs() < 1e-3,
        "the knob should end where the pointer let go, got {value}"
    );
}

#[test]
fn a_release_without_travel_leaves_a_held_slider_where_it_is() {
    let (mut world, entity) = input_canvas(HALF_SLIDER, 200, 200);
    let slider = node_index(&world, entity, "#s");

    pointer_frame(&mut world, [50.0, 5.0], &["LeftButton"]);
    pointer_frame(&mut world, [66.0, 5.0], &["LeftButton"]);
    pointer_frame(&mut world, [66.0, 5.0], &[]);
    let value = slider_value(&world, entity, slider);
    assert!((value - 70.0).abs() < 1e-3, "got {value}");

    pointer_frame(&mut world, [20.0, 5.0], &[]);
    let value = slider_value(&world, entity, slider);
    assert!(
        (value - 70.0).abs() < 1e-3,
        "a pointer that let go moves nothing, got {value}"
    );
}

#[test]
fn a_held_slider_follows_a_whole_burst_of_moves_that_ends_in_its_release() {
    // A drag made while one frame is drawn reaches the next frame whole: every
    // move, one report at a time, then the release, with the press in the
    // frame before them or among them.
    for press_alone in [true, false] {
        let (mut world, entity) = input_canvas(HALF_SLIDER, 200, 200);
        let slider = node_index(&world, entity, "#s");
        if press_alone {
            pointer_frame(&mut world, [50.0, 5.0], &["LeftButton"]);
        }
        let mut frames = world.resource_mut::<acacia_window::WindowInputFrames>();
        frames.begin_frame();
        for x in [50.0, 58.0, 66.0, 74.0, 82.0, 86.0] {
            frames.drive_pointer(PRIMARY_WINDOW_ID, [x, 5.0], &["LeftButton"]);
        }
        frames.drive_pointer(PRIMARY_WINDOW_ID, [86.0, 5.0], &[]);
        interaction_frame(&mut world);

        let value = slider_value(&world, entity, slider);
        assert!(
            (value - 95.0).abs() < 1e-3,
            "pressed in a frame of its own: {press_alone}; the knob should end where \
             the burst let go, got {value}"
        );
    }
}
