use super::*;
use crate::InputUser;
use crate::engine::InputState;

fn gameplay() -> (InputState, crate::ActionId) {
    let config = crate::config::InputConfig::from_asset_toml(
        r#"
[maps.Gameplay.actions.Jump]
type = "Button"
[[maps.Gameplay.actions.Jump.bindings]]
path = "Keyboard/Space"
"#,
    )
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
    let jump = input.action_maps.maps["Gameplay"].actions["Jump"].action_id;
    (input, jump)
}

fn frame(state: InputState, keys: &[&str]) -> Input {
    let mut state = state;
    state.drive_keyboard_held(keys);
    state.resolve_current_raw_state(0.125);
    state.into_input()
}

#[test]
fn a_typed_action_reads_its_users_value_phase_and_history() {
    let (state, id) = gameplay();
    let jump = InputAction::<bool>::from_generated(id.0, "Gameplay/Jump");
    let input = frame(state, &["Space"]);
    assert!(jump.is_valid(&input));
    assert!(jump.is_actuated(&input));
    assert_eq!(jump.phase(&input), ActionPhase::Started);
    assert_eq!(jump.raw_value(&input), InputValue::Bool(true));
    assert!(jump.value(&input));
    assert_eq!(jump.read(&input), Some(true));
    assert!(jump.was_performed_within(&input, Duration::from_secs(1)));
    assert!(!jump.was_canceled_within(&input, Duration::from_secs(1)));
    assert_eq!(jump.press_count(&input, Duration::from_secs(1)), 1);
    let mut history = vec![InputIntent::default(); 8];
    let count = jump.read_history(&input, &mut history, Duration::from_secs(1));
    assert!(count > 0);
    assert_eq!(history[0].phase, ActionPhase::Started);
    assert!(history[..count].iter().all(|intent| intent.action_id == id));
    assert_eq!(jump.read_history(&input, &mut [], Duration::from_secs(1)), 0);

    let input = frame(InputState::from_input(input), &["Space"]);
    assert_eq!(jump.phase(&input), ActionPhase::Performed);
    assert_eq!(jump.phase_duration(&input), Duration::from_millis(125));

    let input = frame(InputState::from_input(input), &[]);
    assert_eq!(jump.phase(&input), ActionPhase::Canceled);
    assert!(jump.was_canceled_within(&input, Duration::from_secs(1)));
    assert!(!jump.is_actuated(&input));
    assert!(!jump.value(&input));

    let input = frame(InputState::from_input(input), &[]);
    assert_eq!(jump.phase(&input), ActionPhase::Waiting);
}

#[test]
fn a_handle_of_another_kind_reads_its_default() {
    let (state, id) = gameplay();
    let input = frame(state, &["Space"]);
    let jump = InputAction::<f32>::from_generated(id.0, "Gameplay/Jump");
    assert_eq!(jump.read(&input), None);
    assert_eq!(jump.value(&input), 0.0);
    assert_eq!(jump.read_value_or_default(&input, 2.0), 2.0);
    let untyped = InputAction::<InputValue>::from_generated(id.0, "Gameplay/Jump");
    assert_eq!(untyped.read(&input), Some(InputValue::Bool(true)));
}

#[test]
fn a_handle_for_a_missing_user_reads_nothing() {
    let (state, id) = gameplay();
    let input = frame(state, &["Space"]);
    let primary = InputAction::<bool>::from_generated(id.0, "Gameplay/Jump");
    assert!(primary.user().is_primary());
    let jump = primary.with_user(InputUser::from_index(5).unwrap());
    assert_ne!(jump, primary);
    assert_eq!(jump.user().index(), Some(5));
    assert!(!jump.is_valid(&input));
    assert!(!jump.is_actuated(&input));
    assert_eq!(jump.phase(&input), ActionPhase::Waiting);
    assert_eq!(jump.phase_duration(&input), Duration::ZERO);
    assert_eq!(jump.raw_value(&input), InputValue::None);
    assert!(!jump.value(&input));
    assert_eq!(jump.press_count(&input, Duration::from_secs(1)), 0);
    assert!(!jump.was_performed_within(&input, Duration::from_secs(1)));
    let mut history = vec![InputIntent::default(); 2];
    assert_eq!(jump.read_history(&input, &mut history, Duration::from_secs(1)), 0);
    assert!(!InputAction::<bool>::from_generated(0, "").is_valid(&input));
}
