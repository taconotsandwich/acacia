fn button_resource(path: &str, interaction: &str) -> InputResource {
    let config = crate::config::InputConfig::from_toml(&format!(
        r#"
[input]
log_capacity = 64
[input.maps.Gameplay.actions.Click]
type = "Button"
[[input.maps.Gameplay.actions.Click.bindings]]
path = "{path}"
{interaction}
"#
    ))
    .unwrap();
    let mut input = InputResource::with_config(&config).unwrap();
    input.context_stack.push(crate::InputContextDescriptor {
        name: "Gameplay".into(),
        priority: 0,
        maps: vec!["Gameplay".into()],
        consume_all: false,
        modal: false,
    });
    input
}

fn poll_button_events(input: &mut InputResource, events: Vec<RawInputEvent>) {
    let mut provider = MockProvider::with_keyboard_and_mouse();
    for event in events {
        provider.enqueue(event);
    }
    input.set_provider(Box::new(provider));
    input.poll_tick(1.0 / 60.0).unwrap();
}

fn button_phases(input: &InputResource) -> Vec<crate::types::ActionPhase> {
    input
        .pending_action_events
        .iter()
        .map(|event| event.phase)
        .collect()
}

#[test]
fn quick_button_click_keeps_both_edges_and_released_snapshot() {
    use crate::types::ActionPhase::{Canceled, Performed, Started};
    for path in ["Keyboard/Space", "Mouse/LeftButton", "Gamepad/South"] {
        let mut input = button_resource(path, "");
        poll_button_events(
            &mut input,
            vec![
                make_event(path, ActionValue::Bool(true)),
                make_event(path, ActionValue::Bool(false)),
            ],
        );
        let action = ActionId(input.interner.lookup("Gameplay/Click").unwrap());
        assert_eq!(
            button_phases(&input),
            vec![Started, Performed, Canceled],
            "{path}"
        );
        assert!(input
            .intent_log
            .was_pressed_this_frame(action, input.frame, None));
        assert!(input
            .intent_log
            .was_released_this_frame(action, input.frame, None));
        assert!(!input.intent_log.is_pressed(action, None));
        let frame = input.last_snapshot().unwrap();
        assert_eq!(
            frame
                .actions
                .iter()
                .map(|state| state.phase)
                .collect::<Vec<_>>(),
            vec![Started, Performed, Canceled]
        );
        let mut replayed = crate::intent_log::IntentLog::new(16);
        crate::snapshot::inject(frame, &mut replayed);
        assert!(replayed.was_pressed_this_frame(action, frame.frame, None));
        assert!(replayed.was_released_this_frame(action, frame.frame, None));
        assert!(!replayed.is_pressed(action, None));
        assert_eq!(
            replayed.current_value(action, None),
            ActionValue::Bool(false)
        );
        poll_button_events(&mut input, vec![]);
        assert!(
            input.pending_action_events.is_empty(),
            "no phantom held frame"
        );
    }
}

#[test]
fn repeated_clicks_and_release_press_keep_provider_order() {
    use crate::types::ActionPhase::{Canceled, Performed, Started};
    let path = "Mouse/LeftButton";
    let mut input = button_resource(path, "");
    poll_button_events(
        &mut input,
        [true, false, true, false, true]
            .into_iter()
            .map(|pressed| make_event(path, ActionValue::Bool(pressed)))
            .collect(),
    );
    assert_eq!(
        button_phases(&input),
        vec![Started, Performed, Canceled, Started, Performed, Canceled, Started, Performed]
    );
    poll_button_events(
        &mut input,
        [false, true]
            .into_iter()
            .map(|pressed| make_event(path, ActionValue::Bool(pressed)))
            .collect(),
    );
    assert_eq!(button_phases(&input), vec![Canceled, Started, Performed]);
    poll_button_events(&mut input, vec![]);
    assert!(button_phases(&input).is_empty());
}

#[test]
fn quick_tap_runs_interaction_without_inventing_hold_time() {
    use crate::types::ActionPhase::{Canceled, Performed, Started};
    for (interaction, finish) in [("Tap(0.2)", Performed), ("Hold(0.2)", Canceled)] {
        let path = "Mouse/LeftButton";
        let mut input = button_resource(path, &format!("interaction = \"{interaction}\""));
        poll_button_events(
            &mut input,
            vec![
                make_event(path, ActionValue::Bool(true)),
                make_event(path, ActionValue::Bool(false)),
            ],
        );
        assert_eq!(button_phases(&input), vec![Started, finish]);
    }
}

#[test]
fn quick_chords_respect_modifier_order_in_the_event_stream() {
    use crate::mapping::{BindingSource, CompositeBinding};
    use crate::types::ActionPhase::{Canceled, Performed, Started};
    let mut input = button_resource("Mouse/LeftButton", "");
    let action = ActionId(input.interner.lookup("Gameplay/Click").unwrap());
    input
        .action_maps
        .maps
        .get_mut("Gameplay")
        .unwrap()
        .bindings
        .get_mut(&action)
        .unwrap()[0]
        .source = BindingSource::Composite(CompositeBinding::OneModifier {
        modifier: "Keyboard/LeftCtrl".into(),
        binding: "Mouse/LeftButton".into(),
    });
    poll_button_events(
        &mut input,
        vec![
            make_event("Mouse/LeftButton", ActionValue::Bool(true)),
            make_event("Mouse/LeftButton", ActionValue::Bool(false)),
            make_event("Keyboard/LeftCtrl", ActionValue::Bool(true)),
        ],
    );
    assert!(
        input.pending_action_events.is_empty(),
        "later modifier cannot create an earlier chord"
    );
    poll_button_events(
        &mut input,
        vec![
            make_event("Mouse/LeftButton", ActionValue::Bool(true)),
            make_event("Mouse/LeftButton", ActionValue::Bool(false)),
            make_event("Keyboard/LeftCtrl", ActionValue::Bool(false)),
        ],
    );
    assert_eq!(button_phases(&input), vec![Started, Performed, Canceled]);
}

#[test]
fn consume_all_context_consumes_both_edges_of_a_quick_click() {
    let path = "Mouse/LeftButton";
    let mut input = button_resource(path, "");
    input.context_stack.push(crate::InputContextDescriptor {
        name: "Modal".into(),
        priority: 10,
        maps: vec!["Gameplay".into()],
        consume_all: true,
        modal: true,
    });
    poll_button_events(
        &mut input,
        vec![
            make_event(path, ActionValue::Bool(true)),
            make_event(path, ActionValue::Bool(false)),
        ],
    );
    let action = ActionId(input.interner.lookup("Gameplay/Click").unwrap());
    assert!(!input.intent_log.was_pressed_this_frame(
        action,
        input.frame,
        Some(crate::intent_log::CONSUME_ALL_BIT)
    ));
    assert!(!input.intent_log.was_released_this_frame(
        action,
        input.frame,
        Some(crate::intent_log::CONSUME_ALL_BIT)
    ));
    assert!(!input
        .intent_log
        .is_pressed(action, Some(crate::intent_log::CONSUME_ALL_BIT)));
}
