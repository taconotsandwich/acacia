use super::*;
use acacia_ui_mount::UIActionQueueExt;
use acacia_window::{WindowEvent, WindowEventKind, WindowTextEvent};

fn begin(world: &mut World) {
    world.resource_mut::<acacia_window::WindowInputFrames>().begin_frame();
    world.resource_mut::<acacia_events::EngineEventQueue>().begin_frame();
}

#[test]
fn keyboard_text_and_composition_are_owned_by_the_reporting_window() {
    let doc = routing_doc("text");
    let (mut world, primary, secondary) = two_window_input_world(&doc, &doc);
    click_on(&mut world, PRIMARY_WINDOW_ID, ON_FIELD);
    click_on(&mut world, SECOND_WINDOW, ON_FIELD);

    begin(&mut world);
    window_text(
        &mut world,
        PRIMARY_WINDOW_ID,
        WindowTextEvent::Committed("primary".into()),
    );
    window_text(&mut world, SECOND_WINDOW, WindowTextEvent::CompositionStarted);
    window_text(
        &mut world,
        SECOND_WINDOW,
        WindowTextEvent::CompositionUpdated {
            text: "候".into(),
            selection: Some((0, 3)),
        },
    );
    step_ui_input(&mut world);
    assert_eq!(
        canvas(&world, primary)
            .direct_text_content(&world, node_index(&world, primary, "#f"))
            .as_deref(),
        Some("primary")
    );
    assert!(canvas(&world, primary).composition(&world).is_none());
    assert_eq!(canvas(&world, secondary).composition(&world).unwrap().preedit, "候");
    assert!(
        canvas(&world, secondary)
            .direct_text_content(&world, node_index(&world, secondary, "#f"))
            .is_none()
    );

    begin(&mut world);
    step_ui_input(&mut world);
    assert_eq!(canvas(&world, secondary).composition(&world).unwrap().preedit, "候");
    begin(&mut world);
    window_text(&mut world, SECOND_WINDOW, WindowTextEvent::Committed("候選".into()));
    window_text(&mut world, SECOND_WINDOW, WindowTextEvent::CompositionEnded);
    step_ui_input(&mut world);
    assert_eq!(
        canvas(&world, secondary)
            .direct_text_content(&world, node_index(&world, secondary, "#f"))
            .as_deref(),
        Some("候選")
    );
    assert_eq!(
        canvas(&world, primary)
            .direct_text_content(&world, node_index(&world, primary, "#f"))
            .as_deref(),
        Some("primary")
    );
    assert!(canvas(&world, secondary).composition(&world).is_none());
    assert_eq!(
        world
            .resource::<acacia_events::EngineEventQueue>()
            .current_frame_ui_actions()
            .iter()
            .filter(|record| record.event.edited() == Some(UIPropertyId::TEXT))
            .map(|record| record.canvas)
            .collect::<Vec<_>>(),
        [secondary]
    );
}

#[test]
fn keyboard_modifiers_do_not_cross_windows() {
    let doc = r#"<!DOCTYPE html><html><head><style>html, body { margin: 0; display: flex; } button { width: 50px; height: 40px; }</style></head><body><button id="a"></button><button id="b"></button><button id="c"></button></body></html>"#;
    let (mut world, primary, secondary) = two_window_input_world(doc, doc);
    click_on(&mut world, PRIMARY_WINDOW_ID, ON_FIELD);
    click_on(&mut world, SECOND_WINDOW, ON_FIELD);
    assert_eq!(focused(&world, primary), Some(node_index(&world, primary, "#a")));
    assert_eq!(focused(&world, secondary), Some(node_index(&world, secondary, "#a")));
    begin(&mut world);
    window_keys(&mut world, PRIMARY_WINDOW_ID, &["ShiftLeft", "Tab"]);
    window_keys(&mut world, SECOND_WINDOW, &["Tab"]);
    step_ui_input(&mut world);
    assert_eq!(focused(&world, primary), Some(node_index(&world, primary, "#c")));
    assert_eq!(focused(&world, secondary), Some(node_index(&world, secondary, "#b")));
    let actions = world.resource::<acacia_events::EngineEventQueue>();
    let frame_actions = actions.current_frame_ui_actions();
    let primary_focus = frame_actions
        .iter()
        .find(|record| record.canvas == primary && record.event.what() == (UIEventId::Focus, UIEventPhase::Start))
        .unwrap();
    let secondary_focus = frame_actions
        .iter()
        .find(|record| record.canvas == secondary && record.event.what() == (UIEventId::Focus, UIEventPhase::Start))
        .unwrap();
    assert!(
        primary_focus
            .event
            .modifiers
            .contains(acacia_ui_api::UIActionModifiers::SHIFT)
    );
    assert!(
        !secondary_focus
            .event
            .modifiers
            .contains(acacia_ui_api::UIActionModifiers::SHIFT)
    );
    drop(actions);

    begin(&mut world);
    window_keys(&mut world, PRIMARY_WINDOW_ID, &["KeyS"]);
    window_keys(&mut world, SECOND_WINDOW, &["ControlLeft", "KeyS"]);
    step_ui_input(&mut world);
    let actions = world.resource::<acacia_events::EngineEventQueue>();
    let frame_actions = actions.current_frame_ui_actions();
    let primary_key = frame_actions
        .iter()
        .find(|record| record.canvas == primary && record.event.what() == (UIEventId::Key, UIEventPhase::Start))
        .unwrap();
    let secondary_key = frame_actions
        .iter()
        .find(|record| record.canvas == secondary && record.event.what() == (UIEventId::Key, UIEventPhase::Start))
        .unwrap();
    assert!(
        !primary_key
            .event
            .modifiers
            .contains(acacia_ui_api::UIActionModifiers::CONTROL)
    );
    assert!(
        secondary_key
            .event
            .modifiers
            .contains(acacia_ui_api::UIActionModifiers::CONTROL)
    );
}

#[test]
fn window_focus_loss_discards_only_its_composition_without_committing() {
    let doc = routing_doc("text");
    let (mut world, primary, secondary) = two_window_input_world(&doc, &doc);
    click_on(&mut world, PRIMARY_WINDOW_ID, ON_FIELD);
    click_on(&mut world, SECOND_WINDOW, ON_FIELD);
    begin(&mut world);
    for (window, text) in [(PRIMARY_WINDOW_ID, "one"), (SECOND_WINDOW, "two")] {
        window_text(
            &mut world,
            window,
            WindowTextEvent::CompositionUpdated {
                text: text.into(),
                selection: None,
            },
        );
    }
    step_ui_input(&mut world);
    begin(&mut world);
    world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .ingest(&WindowEvent {
            id: SECOND_WINDOW,
            kind: WindowEventKind::Focused(false),
        });
    step_ui_input(&mut world);
    assert!(canvas(&world, secondary).composition(&world).is_none());
    assert_eq!(canvas(&world, primary).composition(&world).unwrap().preedit, "one");
    assert!(
        canvas(&world, secondary)
            .direct_text_content(&world, node_index(&world, secondary, "#f"))
            .is_none()
    );
    assert!(
        world
            .resource::<acacia_events::EngineEventQueue>()
            .current_frame_ui_actions()
            .iter()
            .all(|record| record.event.changed() != Some(UIPropertyId::TEXT))
    );
}

#[test]
fn gameplay_keyboard_is_neither_a_ui_source_nor_mutated_by_ui() {
    let doc = routing_doc("text");
    let (mut world, primary, secondary) = two_window_input_world(&doc, &doc);
    click_on(&mut world, PRIMARY_WINDOW_ID, ON_FIELD);
    click_on(&mut world, SECOND_WINDOW, ON_FIELD);
    let mut input = acacia_input::engine::InputState::new();
    input.drive_keyboard_held(&["Tab"]);
    input.raw_state.keyboard.push_text("gameplay");
    world.insert_resource(input.into_input());
    let before = acacia_input::engine::InputState::of(&world.resource::<acacia_input::Input>())
        .raw_state
        .keyboard
        .text_events_this_frame()
        .to_vec();
    begin(&mut world);
    window_text(
        &mut world,
        SECOND_WINDOW,
        WindowTextEvent::Committed("secondary".into()),
    );
    step_ui_input(&mut world);
    assert!(
        canvas(&world, primary)
            .direct_text_content(&world, node_index(&world, primary, "#f"))
            .is_none()
    );
    assert_eq!(
        canvas(&world, secondary)
            .direct_text_content(&world, node_index(&world, secondary, "#f"))
            .as_deref(),
        Some("secondary")
    );
    assert_eq!(
        acacia_input::engine::InputState::of(&world.resource::<acacia_input::Input>())
            .raw_state
            .keyboard
            .text_events_this_frame(),
        before
    );
}
