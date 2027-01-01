#[test]
fn pushing_a_blocking_context_cancels_a_held_gameplay_action() {
    use crate::types::ActionPhase::Canceled;
    let mut input = button_resource("Keyboard/Space", "");
    poll_button_events(
        &mut input,
        vec![make_event("Keyboard/Space", InputValue::Button(true))],
    );
    let action = input.action_maps.action_id("Gameplay/Click").unwrap();
    input
        .action_maps
        .maps
        .insert("Menu".into(), crate::mapping::ActionMap::new("Menu"));
    input
        .primary_mut()
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "Menu".into(),
            priority: 10,
            map: "Menu".into(),
            blocking: crate::InputBlocking::All,
        })
        .expect("input context should fit");
    poll_button_events(&mut input, vec![]);
    assert_eq!(button_phases(&input), vec![Canceled]);
    assert!(!input.primary().intent_log.is_pressed(action));
    assert!(input
        .primary()
        .last_snapshot()
        .unwrap()
        .actions
        .iter()
        .any(|state| { state.action_id == action && state.phase == Canceled }));
    poll_button_events(&mut input, vec![]);
    assert!(button_phases(&input).is_empty());
}

#[test]
fn blocking_a_passthrough_map_clears_its_live_value() {
    let mut input = button_resource("Keyboard/Space", "");
    let action = input.action_maps.action_id("Gameplay/Click").unwrap();
    input
        .action_maps
        .maps
        .get_mut("Gameplay")
        .unwrap()
        .actions
        .get_mut("Click")
        .unwrap()
        .action_type = crate::types::ActionType::PassThrough;
    poll_button_events(
        &mut input,
        vec![make_event("Keyboard/Space", InputValue::Button(true))],
    );
    assert!(input.primary().intent_log.is_pressed(action));
    input
        .action_maps
        .maps
        .insert("Menu".into(), crate::mapping::ActionMap::new("Menu"));
    input
        .primary_mut()
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "Menu".into(),
            priority: 10,
            map: "Menu".into(),
            blocking: crate::InputBlocking::All,
        })
        .expect("input context should fit");
    poll_button_events(&mut input, vec![]);
    assert!(!input.primary().intent_log.is_pressed(action));
    assert_eq!(
        input.primary().intent_log.current_value(action),
        InputValue::Button(false)
    );
    assert_eq!(
        button_phases(&input),
        vec![crate::types::ActionPhase::Canceled]
    );
    assert_eq!(
        input.primary().last_snapshot().unwrap().actions[0].phase,
        crate::types::ActionPhase::Canceled
    );
    poll_button_events(&mut input, vec![]);
    assert!(button_phases(&input).is_empty());
}

#[test]
fn popping_a_map_cancels_a_virtual_held_action() {
    let mut input = button_resource("Keyboard/Space", "");
    let action = input.action_maps.action_id("Gameplay/Click").unwrap();
    input.drive_keyboard_held(&["Space"]);
    input.resolve_current_raw_state(0.25);
    assert!(input.primary().intent_log.is_pressed(action));
    let context = input.primary().context_stack.iter().next().unwrap().id;
    input.primary_mut().context_stack.pop(context).unwrap();
    input.resolve_current_raw_state(0.25);
    assert_eq!(
        button_phases(&input),
        vec![crate::types::ActionPhase::Canceled]
    );
    assert!(!input.primary().intent_log.is_pressed(action));
    assert_eq!(
        input.primary().last_snapshot().unwrap().actions[0].phase,
        crate::types::ActionPhase::Canceled
    );
}

#[test]
fn reactivating_a_map_starts_a_new_hold_window() {
    use crate::types::ActionPhase::{Canceled, Performed, Started};
    let mut input = button_resource("Keyboard/Space", "interaction = \"Hold(1.0)\"");
    input.drive_keyboard_held(&["Space"]);
    input.resolve_current_raw_state(0.25);
    input.resolve_current_raw_state(0.5);
    assert!(button_phases(&input).is_empty());
    input
        .action_maps
        .maps
        .insert("Menu".into(), crate::mapping::ActionMap::new("Menu"));
    let menu = input
        .primary_mut()
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "Menu".into(),
            priority: 10,
            map: "Menu".into(),
            blocking: crate::InputBlocking::All,
        })
        .expect("input context should fit");
    input.resolve_current_raw_state(0.25);
    assert_eq!(button_phases(&input), vec![Canceled]);
    input.resolve_current_raw_state(0.5);
    input.primary_mut().context_stack.pop(menu.id).unwrap();
    input.resolve_current_raw_state(0.25);
    assert!(button_phases(&input).is_empty(), "the hold began before the menu");
    input.drive_keyboard_held::<&str>(&[]);
    input.resolve_current_raw_state(0.25);
    input.drive_keyboard_held(&["Space"]);
    input.resolve_current_raw_state(0.25);
    assert_eq!(button_phases(&input), vec![Started]);
    input.resolve_current_raw_state(0.5);
    assert!(button_phases(&input).is_empty());
    input.resolve_current_raw_state(0.5);
    assert_eq!(button_phases(&input), vec![Performed]);
}
