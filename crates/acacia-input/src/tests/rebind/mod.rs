use super::*;
use crate::control_path::{ActionId, DeviceId};
use crate::mapping::{ActionDef, ActionMap, ActionMapSet, Binding, BindingSource};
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

fn make_event(path: &str, value: ActionValue) -> RawInputEvent {
    RawInputEvent {
        device_id: DeviceId(0),
        control_path: path.to_string(),
        value,
    }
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
    let status = state.poll(&events, 1.0);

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
    let status = state.poll(&events, 1.0);

    assert_eq!(status, RebindStatus::Canceled);
    assert!(!state.is_active());
}

#[test]
fn poll_with_elapsed_timeout_returns_timed_out() {
    let mut state = RebindState::new();
    state.start(make_request(ControlBindingKind::Button, None, 3.0), 0.0);

    let status = state.poll(&[], 4.0);
    assert_eq!(status, RebindStatus::TimedOut);
    assert!(!state.is_active());
}

#[test]
fn poll_with_no_match_returns_listening() {
    let mut state = RebindState::new();
    state.start(make_request(ControlBindingKind::Button, None, 5.0), 0.0);

    let events = vec![make_event("Keyboard/Space", ActionValue::Bool(false))];
    let status = state.poll(&events, 1.0);
    assert_eq!(status, RebindStatus::Listening);
    assert!(state.is_active());
}

#[test]
fn poll_no_active_returns_listening() {
    let mut state = RebindState::new();
    let status = state.poll(&[], 1.0);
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
    let status = state.poll(&events, 1.0);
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

    let events = vec![make_event("Mouse/delta", ActionValue::Vector2([0.5, 0.0]))];
    let status = state.poll(&events, 1.0);
    assert_eq!(
        status,
        RebindStatus::Completed {
            path: "Mouse/delta".to_string()
        }
    );
}

#[test]
fn binding_overrides_load_save_round_trip() {
    let mut overrides = BindingOverrides::default();
    overrides
        .overrides
        .insert("Gameplay.Jump".to_string(), "Keyboard/X".to_string());

    let toml_str = overrides.save().expect("save");
    let loaded = BindingOverrides::load(&toml_str).expect("load");

    assert_eq!(
        loaded.overrides.get("Gameplay.Jump").map(|s| s.as_str()),
        Some("Keyboard/X")
    );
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
    overrides
        .overrides
        .insert("Gameplay.Jump".to_string(), "Keyboard/X".to_string());

    overrides.apply(&mut map_set);

    let binding = &map_set.maps["Gameplay"].bindings[&action_id][0];
    match &binding.source {
        BindingSource::Simple { path } => assert_eq!(path, "Keyboard/X"),
        _ => panic!("expected Simple binding source"),
    }
}
