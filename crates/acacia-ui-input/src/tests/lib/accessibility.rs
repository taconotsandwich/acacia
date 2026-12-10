// What the platform is told a window means, and what it may ask back.
//
// These drive a real canvas through the ordinary frame and then read the
// exchange in acacia-window, the way a backend reads it. Nothing here reaches
// past that boundary: what a screen reader would be handed is what is asserted,
// and a request is made the way a backend makes one.

use acacia_window::{
    WindowAccessibility, WindowAccessibilityNodeId,
    WindowAccessibilityRequest, WindowAccessibilityValue,
};

/// Ask of one node what a platform client asks, and run the pass that carries
/// it out.
fn ask(world: &mut World, target: WindowAccessibilityNodeId, request: WindowAccessibilityRequest) {
    world
        .resource_mut::<WindowAccessibility>()
        .request(PRIMARY_WINDOW_ID, target, request);
    ui_accessibility_action_system(world);
}

#[test]
fn read_only_bindings_update_platform_state_and_refuse_accessibility_edits() {
    let (mut world, entity) = accessible_canvas(
        "<html><body><input id='field' value='node-id' acacia-bind-readonly='locked'></body></html>",
        200,
        100,
        1.0,
    );
    let id = platform_id(&world, entity, "field");
    for locked in [true, false] {
        {
            let store = world.resource_mut::<UiDocumentStore>();
            acacia_ui_mount::set_presentation_binding(
                store.get_mut(entity).unwrap(),
                acacia_ui_api::UiBindingId::from_name("locked"),
                acacia_ui_mount::UiBindingValue::boolean(locked),
            )
            .unwrap();
        }
        let update = publish(&mut world).unwrap();
        let field = stated(&update, id);
        assert_eq!(field.read_only, locked);
        assert!(!field.disabled);
        assert!(field.actions.focus);
        assert_eq!(field.actions.set_text, !locked);
        ask(
            &mut world,
            id,
            WindowAccessibilityRequest::SetText("changed".into()),
        );
        let state = canvas(&world, entity);
        assert_eq!(
            acacia_ui_mount::presentation_text(&state, state.element_handle("field").unwrap()).unwrap(),
            if locked { "node-id" } else { "changed" },
        );
    }
}

#[test]
fn a_frame_that_settled_the_same_way_states_nothing_new() {
    let (mut world, entity) = accessible_canvas(PLATFORM_DOC, 300, 200, 1.0);
    publish(&mut world).expect("the first frame states everything");
    assert!(
        publish(&mut world).is_none(),
        "a frame that changed nothing must not make the platform re-read a whole tree"
    );

    // One control changing is one node changing: the rest of the tree is
    // already what the platform holds.
    let mute = platform_id(&world, entity, "mute");
    ask(&mut world, mute, WindowAccessibilityRequest::Invoke);
    let update = publish(&mut world).expect("a flipped toggle is news");
    assert_eq!(
        update.changed.len(),
        1,
        "only the node whose facts changed is sent again"
    );
    assert_eq!(
        update.changed[0].value,
        WindowAccessibilityValue::Toggle(true)
    );
    assert!(update.removed.is_empty());
}

#[test]
fn what_the_platform_asks_is_what_an_ordinary_interaction_does() {
    let (mut world, entity) = accessible_canvas(PLATFORM_DOC, 300, 200, 1.0);
    publish(&mut world).expect("the first frame states everything");
    let cursor = world.resource::<acacia_events::EngineEventQueue>().ui_next_cursor();

    let name = platform_id(&world, entity, "name");
    let go = platform_id(&world, entity, "go");
    let volume = platform_id(&world, entity, "volume");
    ask(&mut world, name, WindowAccessibilityRequest::Focus);
    ask(&mut world, go, WindowAccessibilityRequest::Invoke);
    ask(
        &mut world,
        volume,
        WindowAccessibilityRequest::SetValue(7.0),
    );
    ask(
        &mut world,
        name,
        WindowAccessibilityRequest::SetText("Ada".to_owned()),
    );

    // Focus is seated where a click would have seated it.
    let input = node_index(&world, entity, "#name");
    assert_eq!(canvas(&world, entity).focused_node, Some(input));

    // The document is what the changes left, read back through the platform.
    let update = publish(&mut world).expect("four changes are news");
    assert_eq!(update.focus, Some(name), "the window names where focus is");
    assert_eq!(
        stated(&update, volume).value,
        WindowAccessibilityValue::Number {
            value: 7.0,
            min: 0.0,
            max: 10.0,
        }
    );
    assert_eq!(
        stated(&update, name).value,
        WindowAccessibilityValue::Text("Ada".to_owned())
    );

    // Every change published the action an ordinary interaction publishes, and
    // no action of its own.
    let published: Vec<_> = world
        .resource::<acacia_events::EngineEventQueue>()
        .ui_actions()
        .iter()
        .filter(|record| record.event.sequence >= cursor)
        .map(|record| (record.event.what(), record.event.changed()))
        .collect();
    assert_eq!(
        published,
        vec![
            ((UiEventId::Focus, UiEventPhase::Start), None),
            ((UiEventId::Command, UiEventPhase::End), None),
            ((UiEventId::Change, UiEventPhase::End), Some(UiPropertyId::VALUE)),
            ((UiEventId::Change, UiEventPhase::End), Some(UiPropertyId::TEXT)),
        ]
    );
}

#[test]
fn a_value_the_platform_sets_reaches_a_number_field_and_no_control_without_one() {
    let (mut world, entity) = accessible_canvas(
        "<html><body><input id='count' type='number' aria-label='count' min='0' max='10' value='4'>\
         <input id='mute' type='checkbox' aria-label='mute'></body></html>",
        200,
        100,
        1.0,
    );
    publish(&mut world).expect("the first frame states everything");
    let cursor = world.resource::<acacia_events::EngineEventQueue>().ui_next_cursor();
    let count = node_index(&world, entity, "#count");

    let mute = platform_id(&world, entity, "mute");
    ask(&mut world, mute, WindowAccessibilityRequest::SetValue(1.0));
    let count_id = platform_id(&world, entity, "count");
    ask(&mut world, count_id, WindowAccessibilityRequest::SetValue(7.0));

    assert_eq!(
        canvas(&world, entity).direct_text_content(count).as_deref(),
        Some("7"),
        "a number field shows the number it was set to"
    );
    let published: Vec<_> = world
        .resource::<acacia_events::EngineEventQueue>()
        .ui_actions()
        .iter()
        .filter(|record| record.event.sequence >= cursor)
        .map(|record| (record.node, record.event.what(), record.event.changed()))
        .collect();
    assert_eq!(
        published,
        vec![(count, (UiEventId::Change, UiEventPhase::End), Some(UiPropertyId::VALUE))],
        "the number field publishes its change, and a toggle holds no number to set"
    );
}

#[test]
fn a_client_may_only_act_on_what_it_was_told() {
    let (mut world, entity) = accessible_canvas(PLATFORM_DOC, 300, 200, 1.0);
    publish(&mut world).expect("the first frame states everything");
    let cursor = world.resource::<acacia_events::EngineEventQueue>().ui_next_cursor();

    // A node no canvas on this window ever published: a request naming it is
    // dropped rather than landing on whatever now sits at that slot.
    ask(
        &mut world,
        WindowAccessibilityNodeId(u64::MAX),
        WindowAccessibilityRequest::Invoke,
    );
    // A disabled control is inert to a screen reader for the same reason it is
    // inert to a pointer.
    let off = platform_id(&world, entity, "off");
    ask(&mut world, off, WindowAccessibilityRequest::Invoke);

    assert!(
        world
            .resource::<acacia_events::EngineEventQueue>()
            .ui_actions()
            .iter()
            .all(|record| record.event.sequence < cursor),
        "neither request may reach the document"
    );
    assert!(
        publish(&mut world).is_none(),
        "and neither may change what the window means"
    );
}

#[test]
fn invoking_a_text_input_through_accessibility_focuses_and_selects_all() {
    let (mut world, entity) = accessible_canvas(
        "<html><body><input id='field' value='alpha'></body></html>",
        200,
        100,
        1.0,
    );
    publish(&mut world).expect("the first frame states everything");
    let id = platform_id(&world, entity, "field");
    let field = node_index(&world, entity, "#field");

    ask(&mut world, id, WindowAccessibilityRequest::Invoke);
    let state = canvas(&world, entity);
    assert_eq!(state.focused_node, Some(field));
    assert!(state.focus_visible);
    assert_eq!(state.selection().range(), 0..5);
}
