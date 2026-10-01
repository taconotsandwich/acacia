// What a pressed pointer is bound to. A press binds the pointer to the element
// it landed on, and until it lifts that element hears everything the pointer
// does, wherever it travels -- while no other canvas is offered the pointer at
// all. Binding is per pointer, so two contacts hold two elements at once.

/// Report `window`'s cursor at `position` holding exactly `buttons`, and route
/// that frame into an action frame of its own, so a test reads exactly what
/// this frame decided.
fn report_pointer(
    world: &mut World,
    window: acacia_window::WindowId,
    position: [f32; 2],
    buttons: &[&str],
) {
    let frames = world.resource_mut::<acacia_window::WindowInputFrames>();
    frames.begin_frame();
    frames.drive_pointer(window, position, buttons);
    route_frame(world);
}

/// What every pointer bound on `window` is holding: the canvas it pressed on
/// and the element it is bound to there, in pointer order.
fn held_on(world: &World, window: acacia_window::WindowId) -> Vec<(acacia_core::Entity, u32)> {
    world
        .resource::<crate::UiPointerCapture>()
        .bound_on(window)
        .map(|(_, canvas, node)| (canvas, node))
        .collect()
}

/// The canvas and element each of this frame's actions of `kind` was addressed
/// to, in the order they were published.
fn addressed(world: &World, kind: UiActionKind) -> Vec<(acacia_core::Entity, u32)> {
    world
        .resource::<UiActionStream>()
        .current_frame_actions()
        .iter()
        .filter(|record| record.event.kind == kind)
        .map(|record| (record.canvas, record.node))
        .collect()
}

/// Two panels stacked down the canvas, one per half, so two contacts can press
/// one each at the same time.
const TWO_PANELS: &str = r#"<html><head><style>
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
        addressed(&world, UiActionKind::PointerMove),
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
        addressed(&world, UiActionKind::PointerUp),
        vec![(canvas_entity, field)],
        "the release belongs to the field that was holding the pointer"
    );
    assert_eq!(
        addressed(&world, UiActionKind::Click),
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

    report_pointer(&mut world, PRIMARY_WINDOW_ID, ON_FIELD, &[]);
    assert_eq!(
        canvas(&world, underneath).hovered_node,
        Some(field),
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
    let (mut world, on_top, _underneath) = stacked_canvases(&routing_doc("crosshair"));

    report_pointer(&mut world, PRIMARY_WINDOW_ID, ON_FIELD, &["LeftButton"]);
    assert_eq!(held_on(&world, PRIMARY_WINDOW_ID).len(), 1);

    world.resource_mut::<UiDocumentStore>().remove(on_top);
    report_pointer(&mut world, PRIMARY_WINDOW_ID, ON_FIELD, &["LeftButton"]);

    assert!(
        held_on(&world, PRIMARY_WINDOW_ID).is_empty(),
        "a canvas that went away cannot still be holding a pointer"
    );
}
