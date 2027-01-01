fn button_resource(path: &str, interaction: &str) -> InputState {
    let config = crate::config::InputConfig::from_asset_toml(&format!(
        r#"

log_capacity = 64
[maps.Gameplay.actions.Click]
type = "Button"
[[maps.Gameplay.actions.Click.bindings]]
path = "{path}"
{interaction}
"#
    ))
    .unwrap();
    let mut input = crate::tests::resource_from_asset(&config).unwrap();
    input
        .primary_mut()
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "Gameplay".into(),
            priority: 0,
            map: "Gameplay".into(),
            blocking: crate::InputBlocking::None,
        })
        .expect("input context should fit");
    input
}

fn poll_button_events(input: &mut InputState, events: Vec<QueuedInputEvent>) {
    let mut provider = MockProvider::with_devices(test_input_devices());
    for event in events {
        provider.enqueue(event);
    }
    input.set_provider(Box::new(provider));
    input.poll_tick(1.0 / 60.0).unwrap();
}

fn button_phases(input: &InputState) -> Vec<crate::types::ActionPhase> {
    input
        .primary()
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
                make_event(path, InputValue::Button(true)),
                make_event(path, InputValue::Button(false)),
            ],
        );
        let action = input.action_maps.action_id("Gameplay/Click").unwrap();
        assert_eq!(
            button_phases(&input),
            vec![Started, Performed, Canceled],
            "{path}"
        );
        assert!(input
            .primary()
            .intent_log
            .was_pressed_this_frame(action, input.frame));
        assert!(input
            .primary()
            .intent_log
            .was_released_this_frame(action, input.frame));
        assert!(!input.primary().intent_log.is_pressed(action));
        let frame = input.primary().last_snapshot().unwrap();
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
        assert!(replayed.was_pressed_this_frame(action, frame.frame));
        assert!(replayed.was_released_this_frame(action, frame.frame));
        assert!(!replayed.is_pressed(action));
        assert_eq!(replayed.current_value(action), InputValue::Button(false));
        poll_button_events(&mut input, vec![]);
        assert!(
            input.primary().pending_action_events.is_empty(),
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
            .map(|pressed| make_event(path, InputValue::Button(pressed)))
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
            .map(|pressed| make_event(path, InputValue::Button(pressed)))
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
                make_event(path, InputValue::Button(true)),
                make_event(path, InputValue::Button(false)),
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
    let action = input.action_maps.action_id("Gameplay/Click").unwrap();
    input
        .action_maps
        .maps
        .get_mut("Gameplay")
        .unwrap()
        .bindings
        .get_mut(&action)
        .unwrap()[0]
        .source = BindingSource::Composite(CompositeBinding::OneModifier {
        modifier: "Keyboard/ControlLeft".into(),
        binding: "Mouse/LeftButton".into(),
    });
    poll_button_events(
        &mut input,
        vec![
            make_event("Mouse/LeftButton", InputValue::Button(true)),
            make_event("Mouse/LeftButton", InputValue::Button(false)),
            make_event("Keyboard/ControlLeft", InputValue::Button(true)),
        ],
    );
    assert!(
        input.primary().pending_action_events.is_empty(),
        "later modifier cannot create an earlier chord"
    );
    poll_button_events(
        &mut input,
        vec![
            make_event("Mouse/LeftButton", InputValue::Button(true)),
            make_event("Mouse/LeftButton", InputValue::Button(false)),
            make_event("Keyboard/ControlLeft", InputValue::Button(false)),
        ],
    );
    assert_eq!(button_phases(&input), vec![Started, Performed, Canceled]);
}

#[test]
fn all_blocking_preserves_its_own_short_click() {
    let path = "Mouse/LeftButton";
    let mut input = button_resource(path, "");
    input
        .primary_mut()
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "Modal".into(),
            priority: 10,
            map: "Gameplay".into(),
            blocking: crate::InputBlocking::All,
        })
        .expect("input context should fit");
    poll_button_events(
        &mut input,
        vec![
            make_event(path, InputValue::Button(true)),
            make_event(path, InputValue::Button(false)),
        ],
    );
    assert_eq!(
        button_phases(&input),
        vec![
            crate::ActionPhase::Started,
            crate::ActionPhase::Performed,
            crate::ActionPhase::Canceled
        ]
    );
}
