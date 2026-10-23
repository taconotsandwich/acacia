use super::*;
use crate::control_path::{ActionId, DeviceId};
use crate::mapping::{ActionDef, ActionMap, ActionMapSet, Binding, BindingSource};
use crate::provider::QueuedInputEvent;
use crate::types::{ActionType, ActionValueType};

fn make_request(
    expected_type: ControlBindingKind,
    cancel_path: Option<&str>,
    timeout: f64,
) -> RebindRequest {
    RebindRequest {
        action_id: ActionId(1),
        expected_type,
        cancel_path: cancel_path.map(|s| s.to_string()),
        timeout_secs: timeout,
    }
}

fn make_event(path: &str, value: ActionValue) -> QueuedInputEvent {
    QueuedInputEvent {
        device_id: DeviceId(0),
        control_path: path.to_owned().into(),
        value,
    }
}

/// Polls `state` with `events`, their paths interned in a fresh interner.
fn poll_rebind(state: &mut RebindState, events: &[QueuedInputEvent], time: f64) -> RebindStatus {
    let mut controls = ControlPathInterner::new();
    let events: Vec<RawInputEvent> = events
        .iter()
        .map(|event| event.clone().intern(&mut controls))
        .collect();
    state.poll(&events, &controls, time)
}

#[test]
fn rebind_state_starts_inactive() {
    let state = RebindState::new();
    assert!(!state.is_active());
}

#[test]
fn start_makes_active() {
    let mut state = RebindState::new();
    state.start(make_request(ControlBindingKind::Button, None, 5.0), 0.0);
    assert!(state.is_active());
}

#[test]
fn cancel_clears_active() {
    let mut state = RebindState::new();
    state.start(make_request(ControlBindingKind::Button, None, 5.0), 0.0);
    state.cancel();
    assert!(!state.is_active());
}

#[test]
fn poll_with_matching_button_returns_completed() {
    let mut state = RebindState::new();
    state.start(make_request(ControlBindingKind::Button, None, 5.0), 0.0);

    let events = vec![make_event("Keyboard/Space", ActionValue::Bool(true))];
    let status = poll_rebind(&mut state, &events, 1.0);

    assert_eq!(
        status,
        RebindStatus::Completed {
            path: "Keyboard/Space".to_string()
        }
    );
    assert!(!state.is_active());
}

#[test]
fn poll_with_cancel_path_returns_canceled() {
    let mut state = RebindState::new();
    state.start(
        make_request(ControlBindingKind::Button, Some("Keyboard/Escape"), 5.0),
        0.0,
    );

    let events = vec![make_event("Keyboard/Escape", ActionValue::Bool(true))];
    let status = poll_rebind(&mut state, &events, 1.0);

    assert_eq!(status, RebindStatus::Canceled);
    assert!(!state.is_active());
}

#[test]
fn poll_with_elapsed_timeout_returns_timed_out() {
    let mut state = RebindState::new();
    state.start(make_request(ControlBindingKind::Button, None, 3.0), 0.0);

    let status = poll_rebind(&mut state, &[], 4.0);
    assert_eq!(status, RebindStatus::TimedOut);
    assert!(!state.is_active());
}

#[test]
fn poll_with_no_match_returns_listening() {
    let mut state = RebindState::new();
    state.start(make_request(ControlBindingKind::Button, None, 5.0), 0.0);

    let events = vec![make_event("Keyboard/Space", ActionValue::Bool(false))];
    let status = poll_rebind(&mut state, &events, 1.0);
    assert_eq!(status, RebindStatus::Listening);
    assert!(state.is_active());
}

#[test]
fn poll_no_active_returns_listening() {
    let mut state = RebindState::new();
    let status = poll_rebind(&mut state, &[], 1.0);
    assert_eq!(status, RebindStatus::Listening);
}

#[test]
fn poll_axis_match() {
    let mut state = RebindState::new();
    state.start(make_request(ControlBindingKind::Axis, None, 5.0), 0.0);

    let events = vec![make_event(
        "Gamepad/axis/LeftStickX",
        ActionValue::Axis(0.9),
    )];
    let status = poll_rebind(&mut state, &events, 1.0);
    assert_eq!(
        status,
        RebindStatus::Completed {
            path: "Gamepad/axis/LeftStickX".to_string()
        }
    );
}

#[test]
fn poll_vector2_match() {
    let mut state = RebindState::new();
    state.start(make_request(ControlBindingKind::Vector2, None, 5.0), 0.0);

    let events = vec![make_event(
        "Gamepad/LeftStick",
        ActionValue::Vector2([0.75, 0.0]),
    )];
    let status = poll_rebind(&mut state, &events, 1.0);
    assert_eq!(
        status,
        RebindStatus::Completed {
            path: "Gamepad/LeftStick".to_string()
        }
    );
}

#[test]
fn binding_overrides_reset_restores_the_authored_path() {
    let config = crate::config::InputConfig::from_asset_toml(
        r#"
[maps.Gameplay.actions.Jump]
type="Button"
[[maps.Gameplay.actions.Jump.bindings]]
path="Keyboard/Space"
"#,
    )
    .unwrap();
    let mut input = crate::tests::resource_from_asset(&config).unwrap();
    let action = input.action_maps.maps["Gameplay"].actions["Jump"].action_id;
    let slot = input
        .binding_slot(
            input.primary_user(),
            action,
            "",
            0,
            InputCompositePart::None,
        )
        .unwrap();
    assert!(!input.binding_is_valid(&InputBindingSlot::default()));
    input.override_binding(&slot, "Keyboard/Enter").unwrap();
    assert_eq!(input.binding_path(&slot).unwrap(), "Keyboard/Enter");
    assert_eq!(input.binding_default_path(&slot).unwrap(), "Keyboard/Space");
    assert!(input.binding_is_overridden(&slot).unwrap());
    input.reset_binding(&slot).unwrap();
    assert_eq!(input.binding_path(&slot).unwrap(), "Keyboard/Space");
    assert!(!input.binding_is_overridden(&slot).unwrap());
}

#[test]
fn binding_overrides_apply_modifies_binding_path() {
    let action_id = ActionId(1);

    let mut map = ActionMap::new("Gameplay");
    map.actions.insert(
        "Jump".to_string(),
        ActionDef {
            key: "Jump".to_string(),
            name: "Jump".to_string(),
            action_type: ActionType::Button,
            value_type: ActionValueType::from_action_type(ActionType::Button),
            action_id,
        },
    );
    map.bindings.insert(
        action_id,
        vec![Binding {
            id: None,
            source: BindingSource::Simple {
                path: "Keyboard/Space".to_string(),
            },
            scheme: String::new(),
            processors: vec![],
            interaction: None,
        }],
    );

    let mut map_set = ActionMapSet::new();
    map_set.maps.insert("Gameplay".to_string(), map);

    let mut overrides = BindingOverrides::default();
    let key = crate::rebind::slots::BindingSlotKey::from_index(
        &map_set,
        action_id,
        "",
        0,
        InputCompositePart::None,
    )
    .unwrap();
    overrides.insert(key, "Jump".into(), "Keyboard/KeyX".into());

    overrides.apply(&mut map_set);

    let binding = &map_set.maps["Gameplay"].bindings[&action_id][0];
    match &binding.source {
        BindingSource::Simple { path } => assert_eq!(path, "Keyboard/KeyX"),
        _ => panic!("expected Simple binding source"),
    }
}

include!("filtering.rs");
