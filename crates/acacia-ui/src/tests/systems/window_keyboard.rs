use super::*;
use acacia_window::{WindowEvent, WindowEventKind, WindowTextEvent};

fn begin(world: &mut World) {
    world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .begin_frame();
    world.resource_mut::<UiActionStream>().begin_frame();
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
    window_text(
        &mut world,
        SECOND_WINDOW,
        WindowTextEvent::CompositionStarted,
    );
    window_text(
        &mut world,
        SECOND_WINDOW,
        WindowTextEvent::CompositionUpdated {
            text: "候".into(),
            selection: Some((0, 3)),
        },
    );
    ui_input_system(&mut world);
    assert_eq!(
        canvas(&world, primary)
            .direct_text_content(node_index(&world, primary, "#f"))
            .as_deref(),
        Some("primary")
    );
    assert!(canvas(&world, primary).composition().is_none());
    assert_eq!(
        canvas(&world, secondary).composition().unwrap().preedit,
        "候"
    );
    assert!(
        canvas(&world, secondary)
            .direct_text_content(node_index(&world, secondary, "#f"))
            .is_none()
    );

    begin(&mut world);
    ui_input_system(&mut world);
    assert_eq!(
        canvas(&world, secondary).composition().unwrap().preedit,
        "候"
    );
    begin(&mut world);
    window_text(
        &mut world,
        SECOND_WINDOW,
        WindowTextEvent::Committed("候選".into()),
    );
    window_text(&mut world, SECOND_WINDOW, WindowTextEvent::CompositionEnded);
    ui_input_system(&mut world);
    assert_eq!(
        canvas(&world, secondary)
            .direct_text_content(node_index(&world, secondary, "#f"))
            .as_deref(),
        Some("候選")
    );
    assert_eq!(
        canvas(&world, primary)
            .direct_text_content(node_index(&world, primary, "#f"))
            .as_deref(),
        Some("primary")
    );
    assert!(canvas(&world, secondary).composition().is_none());
    assert_eq!(
        world
            .resource::<UiActionStream>()
            .current_frame_actions()
            .iter()
            .filter(|record| record.event.changed() == Some(UiPropertyId::TEXT))
            .map(|record| record.canvas)
            .collect::<Vec<_>>(),
        [secondary]
    );
}

#[test]
fn keyboard_modifiers_and_shortcuts_do_not_cross_windows() {
    let doc = r#"<html><head><style>html, body { margin: 0; display: flex; } button { width: 50px; height: 40px; }</style></head><body><button id="a"></button><button id="b" data-shortcut="Ctrl+KeyS" data-action="save"></button><button id="c"></button></body></html>"#;
    let (mut world, primary, secondary) = two_window_input_world(doc, doc);
    click_on(&mut world, PRIMARY_WINDOW_ID, ON_FIELD);
    click_on(&mut world, SECOND_WINDOW, ON_FIELD);
    // A press takes no focus to a button, as in Slint, so Tab seats it on the
    // first button of each window.
    for keys in [&["Tab"][..], &[]] {
        begin(&mut world);
        window_keys(&mut world, PRIMARY_WINDOW_ID, keys);
        window_keys(&mut world, SECOND_WINDOW, keys);
        ui_input_system(&mut world);
    }
    assert_eq!(
        focused(&world, primary),
        Some(node_index(&world, primary, "#a"))
    );
    begin(&mut world);
    window_keys(&mut world, PRIMARY_WINDOW_ID, &["ShiftLeft", "Tab"]);
    window_keys(&mut world, SECOND_WINDOW, &["Tab"]);
    ui_input_system(&mut world);
    assert_eq!(
        focused(&world, primary),
        Some(node_index(&world, primary, "#c"))
    );
    assert_eq!(
        focused(&world, secondary),
        Some(node_index(&world, secondary, "#b"))
    );
    let actions = world.resource::<UiActionStream>();
    let primary_focus = actions
        .current_frame_actions()
        .iter()
        .find(|record| {
            record.canvas == primary
                && record.event.what() == (UiEventId::Focus, UiEventPhase::Start)
        })
        .unwrap();
    let secondary_focus = actions
        .current_frame_actions()
        .iter()
        .find(|record| {
            record.canvas == secondary
                && record.event.what() == (UiEventId::Focus, UiEventPhase::Start)
        })
        .unwrap();
    assert!(
        primary_focus
            .event
            .modifiers
            .contains(acacia_ui_api::UiActionModifiers::SHIFT)
    );
    assert!(
        !secondary_focus
            .event
            .modifiers
            .contains(acacia_ui_api::UiActionModifiers::SHIFT)
    );
    drop(actions);

    begin(&mut world);
    window_keys(&mut world, PRIMARY_WINDOW_ID, &["KeyS"]);
    window_keys(&mut world, SECOND_WINDOW, &["ControlLeft", "KeyS"]);
    ui_input_system(&mut world);
    assert_eq!(
        world
            .resource::<UiActionStream>()
            .current_frame_actions()
            .iter()
            .filter(|record| record.event.what() == (UiEventId::Command, UiEventPhase::End))
            .map(|record| record.canvas)
            .collect::<Vec<_>>(),
        [secondary]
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
    ui_input_system(&mut world);
    begin(&mut world);
    world
        .resource_mut::<acacia_window::WindowInputFrames>()
        .ingest(&WindowEvent {
            id: SECOND_WINDOW,
            kind: WindowEventKind::Focused(false),
        });
    ui_input_system(&mut world);
    assert!(canvas(&world, secondary).composition().is_none());
    assert_eq!(
        canvas(&world, primary).composition().unwrap().preedit,
        "one"
    );
    assert!(
        canvas(&world, secondary)
            .direct_text_content(node_index(&world, secondary, "#f"))
            .is_none()
    );
    assert!(
        world
            .resource::<UiActionStream>()
            .current_frame_actions()
            .iter()
            .all(|record| record.event.changed() != Some(UiPropertyId::TEXT))
    );
}

#[test]
fn gameplay_keyboard_is_neither_a_ui_source_nor_mutated_by_ui() {
    let doc = routing_doc("text");
    let (mut world, primary, secondary) = two_window_input_world(&doc, &doc);
    click_on(&mut world, PRIMARY_WINDOW_ID, ON_FIELD);
    click_on(&mut world, SECOND_WINDOW, ON_FIELD);
    let mut input = acacia_input::InputResource::new();
    input.drive_keyboard_held(&["Tab"]);
    input.raw_state.keyboard.push_text("gameplay");
    world.insert_resource(input);
    let before = world
        .resource::<acacia_input::InputResource>()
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
    ui_input_system(&mut world);
    assert!(
        canvas(&world, primary)
            .direct_text_content(node_index(&world, primary, "#f"))
            .is_none()
    );
    assert_eq!(
        canvas(&world, secondary)
            .direct_text_content(node_index(&world, secondary, "#f"))
            .as_deref(),
        Some("secondary")
    );
    assert_eq!(
        world
            .resource::<acacia_input::InputResource>()
            .raw_state
            .keyboard
            .text_events_this_frame(),
        before
    );
}
