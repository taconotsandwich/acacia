/// Aim on the right mouse button, Light on J and Heavy on K, then `action`
/// on `key` with `interaction`.
fn trigger_resource(action: &str, key: &str, interaction: &str) -> InputState {
    let config = crate::config::InputConfig::from_asset_toml(&format!(
        r#"
log_capacity = 64
[maps.Gameplay.actions.Aim]
type = "Button"
bindings = [{{ path = "Mouse/RightButton" }}]
[maps.Gameplay.actions.Light]
type = "Button"
bindings = [{{ path = "Keyboard/KeyJ" }}]
[maps.Gameplay.actions.Heavy]
type = "Button"
bindings = [{{ path = "Keyboard/KeyK" }}]
[maps.Gameplay.actions.{action}]
type = "Button"
bindings = [{{ path = "Keyboard/{key}", interaction = "{interaction}" }}]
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

fn trigger_phases(input: &InputState, action: &str) -> Vec<crate::types::ActionPhase> {
    let action = input.action_maps.action_id(action).unwrap();
    input
        .primary()
        .pending_action_events
        .iter()
        .filter(|event| event.action_id == action)
        .map(|event| event.phase)
        .collect()
}

#[test]
fn a_chorded_binding_presses_only_while_its_chord_is_pressed() {
    use crate::types::ActionPhase::{Canceled, Performed, Started};
    // The chorded action sorts before its chord, and still sees the chord of
    // the same frame.
    let mut input = trigger_resource("Aimed", "Space", "Chorded(Gameplay/Aim)");
    poll_button_events(&mut input, vec![press("Keyboard/Space")]);
    assert!(trigger_phases(&input, "Gameplay/Aimed").is_empty(), "no chord, no press");

    poll_button_events(&mut input, vec![press("Mouse/RightButton")]);
    assert_eq!(trigger_phases(&input, "Gameplay/Aimed"), [Started, Performed]);
    let aimed = input.action_maps.action_id("Gameplay/Aimed").unwrap();
    assert!(input.primary().intent_log.is_pressed(aimed));

    poll_button_events(&mut input, vec![release("Mouse/RightButton")]);
    assert_eq!(trigger_phases(&input, "Gameplay/Aimed"), [Canceled]);
    assert!(!input.primary().intent_log.is_pressed(aimed), "the held binding no longer presses");

    poll_button_events(&mut input, vec![press("Mouse/RightButton")]);
    assert_eq!(trigger_phases(&input, "Gameplay/Aimed"), [Started, Performed]);
    poll_button_events(&mut input, vec![release("Keyboard/Space")]);
    assert_eq!(trigger_phases(&input, "Gameplay/Aimed"), [Canceled]);
}

#[test]
fn a_combo_presses_after_its_steps_in_order_within_the_window() {
    use crate::types::ActionPhase::{Canceled, Performed, Started};
    let combo = "Combo(0.1, Gameplay/Light, Gameplay/Heavy)";
    let mut input = trigger_resource("Finisher", "KeyL", combo);
    for key in ["Keyboard/KeyJ", "Keyboard/KeyK"] {
        poll_button_events(&mut input, vec![press(key)]);
        poll_button_events(&mut input, vec![release(key)]);
    }
    poll_button_events(&mut input, vec![press("Keyboard/KeyL")]);
    assert_eq!(trigger_phases(&input, "Gameplay/Finisher"), [Started, Performed]);
    for _ in 0..12 {
        poll_button_events(&mut input, vec![]);
        assert!(trigger_phases(&input, "Gameplay/Finisher").is_empty(), "a started combo holds");
    }
    poll_button_events(&mut input, vec![release("Keyboard/KeyL")]);
    assert_eq!(trigger_phases(&input, "Gameplay/Finisher"), [Canceled]);

    for key in ["Keyboard/KeyK", "Keyboard/KeyJ"] {
        poll_button_events(&mut input, vec![press(key), release(key)]);
    }
    poll_button_events(&mut input, vec![press("Keyboard/KeyL")]);
    assert!(trigger_phases(&input, "Gameplay/Finisher").is_empty(), "steps out of order");
    poll_button_events(&mut input, vec![release("Keyboard/KeyL")]);

    for key in ["Keyboard/KeyJ", "Keyboard/KeyK"] {
        poll_button_events(&mut input, vec![press(key), release(key)]);
    }
    for _ in 0..7 {
        poll_button_events(&mut input, vec![]);
    }
    poll_button_events(&mut input, vec![press("Keyboard/KeyL")]);
    assert!(trigger_phases(&input, "Gameplay/Finisher").is_empty(), "the last step is too old");
}

#[test]
fn a_pulse_performs_on_the_press_and_at_each_interval_while_held() {
    use crate::types::ActionPhase::{Canceled, Performed, Started};
    let mut input = trigger_resource("Scroll", "Space", "Pulse(0.04)");
    poll_button_events(&mut input, vec![press("Keyboard/Space")]);
    assert_eq!(trigger_phases(&input, "Gameplay/Scroll"), [Started, Performed]);
    let mut pulses = 0;
    for _ in 0..9 {
        poll_button_events(&mut input, vec![]);
        let phases = trigger_phases(&input, "Gameplay/Scroll");
        assert!(phases.iter().all(|phase| *phase == Performed));
        pulses += phases.len();
    }
    assert_eq!(pulses, 3, "pulses at 0.04, 0.08 and 0.12 s, frames of 1/60 s");
    poll_button_events(&mut input, vec![release("Keyboard/Space")]);
    assert_eq!(trigger_phases(&input, "Gameplay/Scroll"), [Canceled]);
}

#[test]
fn an_interaction_that_names_an_undeclared_action_does_not_load() {
    let config = crate::config::InputConfig::from_asset_toml(
        r#"
[maps.Gameplay.actions.Aimed]
type = "Button"
bindings = [{ path = "Keyboard/Space", interaction = "Chorded(Gameplay/Missing)" }]
"#,
    )
    .unwrap();
    assert!(matches!(
        crate::tests::resource_from_asset(&config),
        Err(crate::config::InputConfigError::UnknownInteractionAction(action)) if action == "Gameplay/Aimed"
    ));
}
