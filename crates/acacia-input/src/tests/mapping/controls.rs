    use super::*;
    use crate::accessibility::AccessibilityConfig;
    use crate::control_path::DeviceId;
    use crate::raw::gamepad::GamepadState;
    use crate::types::GamepadModel;

    #[test]
    fn resolve_control_value_keyboard_press() {
        let mut interner = ControlPathInterner::new();
        let id = interner.intern("Keyboard/Space");
        let mut raw = RawDeviceState::new();
        raw.keyboard.press(ControlId(id));
        let value = resolve_control_value("Keyboard/Space", &raw, &interner);
        assert_eq!(value, ActionValue::Bool(true));
    }

    #[test]
    fn resolve_control_value_keyboard_not_pressed() {
        let mut interner = ControlPathInterner::new();
        interner.intern("Keyboard/Space");
        let raw = RawDeviceState::new();
        let value = resolve_control_value("Keyboard/Space", &raw, &interner);
        assert_eq!(value, ActionValue::Bool(false));
    }

    #[test]
    fn resolve_control_value_unknown_path_returns_default() {
        let interner = ControlPathInterner::new();
        let raw = RawDeviceState::new();
        let value = resolve_control_value("Unknown/device/control", &raw, &interner);
        assert_eq!(value, ActionValue::default());
    }

    #[test]
    fn resolve_control_value_custom_provider_path() {
        let mut interner = ControlPathInterner::new();
        let id = interner.intern("VRController/Left/Trigger");
        let mut raw = RawDeviceState::new();
        raw.set_generic(ControlId(id), ActionValue::Axis(0.75));

        let value = resolve_control_value("VRController/Left/Trigger", &raw, &interner);

        assert_eq!(value, ActionValue::Axis(0.75));
    }

    #[test]
    fn resolve_control_value_mouse_uses_canonical_control_names() {
        let interner = ControlPathInterner::new();
        let mut raw = RawDeviceState::new();
        raw.mouse.position = [10.0, 20.0];
        raw.mouse.delta = [3.0, -2.0];
        raw.mouse.scroll_delta = [0.0, 1.0];

        assert_eq!(
            resolve_control_value("Mouse/Position", &raw, &interner),
            ActionValue::Vector2([10.0, 20.0])
        );
        assert_eq!(
            resolve_control_value("Mouse/Delta", &raw, &interner),
            ActionValue::Vector2([3.0, -2.0])
        );
        assert_eq!(
            resolve_control_value("Mouse/ScrollDelta", &raw, &interner),
            ActionValue::Vector2([0.0, 1.0])
        );
    }

    #[test]
    fn resolve_control_value_rejects_mouse_aliases() {
        let interner = ControlPathInterner::new();
        let mut raw = RawDeviceState::new();
        raw.mouse.position = [10.0, 20.0];
        raw.mouse.delta = [3.0, -2.0];
        raw.mouse.scroll_delta = [0.0, 1.0];

        assert_eq!(
            resolve_control_value("Mouse/position", &raw, &interner),
            ActionValue::Bool(false)
        );
        assert_eq!(
            resolve_control_value("Mouse/delta", &raw, &interner),
            ActionValue::Bool(false)
        );
        assert_eq!(
            resolve_control_value("Mouse/scrollDelta", &raw, &interner),
            ActionValue::Bool(false)
        );
        assert_eq!(
            resolve_control_value("Mouse/scroll_delta", &raw, &interner),
            ActionValue::Bool(false)
        );
        assert_eq!(
            resolve_control_value("Mouse/scroll", &raw, &interner),
            ActionValue::Bool(false)
        );
    }

    #[test]
    fn resolve_composite_wasd_w_pressed_gives_positive_y() {
        let mut interner = ControlPathInterner::new();
        interner.intern("Keyboard/W");
        interner.intern("Keyboard/S");
        interner.intern("Keyboard/A");
        interner.intern("Keyboard/D");
        let w_id = interner.lookup("Keyboard/W").unwrap();
        let mut raw = RawDeviceState::new();
        raw.keyboard.press(ControlId(w_id));
        let value = resolve_composite(&CompositeBinding::Wasd, &raw, &interner);
        if let ActionValue::Vector2([x, y]) = value {
            assert!((x).abs() < 1e-6, "x should be 0, got {x}");
            assert!(y > 0.0, "y should be positive, got {y}");
        } else {
            panic!("expected Vector2, got {value:?}");
        }
    }

    #[test]
    fn resolve_composite_wasd_a_and_w_normalizes() {
        let mut interner = ControlPathInterner::new();
        interner.intern("Keyboard/W");
        interner.intern("Keyboard/S");
        interner.intern("Keyboard/A");
        interner.intern("Keyboard/D");
        let w_id = interner.lookup("Keyboard/W").unwrap();
        let a_id = interner.lookup("Keyboard/A").unwrap();
        let mut raw = RawDeviceState::new();
        raw.keyboard.press(ControlId(w_id));
        raw.keyboard.press(ControlId(a_id));
        let value = resolve_composite(&CompositeBinding::Wasd, &raw, &interner);
        if let ActionValue::Vector2([x, y]) = value {
            let mag = (x * x + y * y).sqrt();
            assert!(
                (mag - 1.0).abs() < 1e-5,
                "magnitude should be ~1.0, got {mag}"
            );
        } else {
            panic!("expected Vector2");
        }
    }

    #[test]
    fn resolve_composite_two_key_positive() {
        let mut interner = ControlPathInterner::new();
        interner.intern("Keyboard/E");
        interner.intern("Keyboard/Q");
        let e_id = interner.lookup("Keyboard/E").unwrap();
        let mut raw = RawDeviceState::new();
        raw.keyboard.press(ControlId(e_id));
        let value = resolve_composite(
            &CompositeBinding::TwoKey {
                negative: "Keyboard/Q".to_string(),
                positive: "Keyboard/E".to_string(),
            },
            &raw,
            &interner,
        );
        assert_eq!(value, ActionValue::Axis(1.0));
    }

    #[test]
    fn resolve_composite_two_key_negative() {
        let mut interner = ControlPathInterner::new();
        interner.intern("Keyboard/E");
        interner.intern("Keyboard/Q");
        let q_id = interner.lookup("Keyboard/Q").unwrap();
        let mut raw = RawDeviceState::new();
        raw.keyboard.press(ControlId(q_id));
        let value = resolve_composite(
            &CompositeBinding::TwoKey {
                negative: "Keyboard/Q".to_string(),
                positive: "Keyboard/E".to_string(),
            },
            &raw,
            &interner,
        );
        assert_eq!(value, ActionValue::Axis(-1.0));
    }

    #[test]
    fn phase_transition_zero_to_nonzero_is_started() {
        let mut interner = ControlPathInterner::new();
        let id = interner.intern("Keyboard/Space");

        let mut raw = RawDeviceState::new();
        raw.keyboard.press(ControlId(id));

        let mut log = IntentLog::new(16);
        let mut accessibility = AccessibilityState::new(AccessibilityConfig::default());
        let mut prev_values: HashMap<ActionId, ActionValue> = HashMap::default();

        let action_id = ActionId(1);
        let mut action_map = ActionMap::new("gameplay");
        action_map.actions.insert(
            "jump".to_string(),
            ActionDef {
                name: "jump".to_string(),
                action_type: ActionType::Button,
                value_type: ActionValueType::from_action_type(ActionType::Button),
                action_id,
            },
        );
        action_map.bindings.insert(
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
        map_set.maps.insert("gameplay".to_string(), action_map);

        resolve_bindings(
            &map_set,
            &["gameplay"],
            &raw,
            &interner,
            &mut log,
            &mut accessibility,
            1.0,
            1,
            &mut prev_values,
            &mut Vec::new(),
            &mut HashMap::default(),
            1.0 / 60.0,
        );

        assert!(log.was_pressed_this_frame(action_id, 1, None));
    }

    #[test]
    fn phase_transition_nonzero_to_nonzero_keeps_live_value_without_a_phase() {
        let mut interner = ControlPathInterner::new();
        let id = interner.intern("Keyboard/Space");

        let action_id = ActionId(1);
        let mut action_map = ActionMap::new("gameplay");
        action_map.actions.insert(
            "jump".to_string(),
            ActionDef {
                name: "jump".to_string(),
                action_type: ActionType::Button,
                value_type: ActionValueType::from_action_type(ActionType::Button),
                action_id,
            },
        );
        action_map.bindings.insert(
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
        map_set.maps.insert("gameplay".to_string(), action_map);

        let mut prev_values: HashMap<ActionId, ActionValue> = HashMap::default();
        prev_values.insert(action_id, ActionValue::Bool(true));

        let mut raw = RawDeviceState::new();
        raw.keyboard.press(ControlId(id));

        let mut log = IntentLog::new(16);
        let mut accessibility = AccessibilityState::new(AccessibilityConfig::default());

        resolve_bindings(
            &map_set,
            &["gameplay"],
            &raw,
            &interner,
            &mut log,
            &mut accessibility,
            2.0,
            2,
            &mut prev_values,
            &mut Vec::new(),
            &mut HashMap::default(),
            1.0 / 60.0,
        );

        let history = log.read_history(action_id, 2.0, 1.0);
        assert!(history.is_empty());
        assert_eq!(log.current_value(action_id, None), ActionValue::Bool(true));
    }

    #[test]
    fn phase_transition_nonzero_to_zero_is_canceled() {
        let mut interner = ControlPathInterner::new();
        interner.intern("Keyboard/Space");

        let action_id = ActionId(1);
        let mut action_map = ActionMap::new("gameplay");
        action_map.actions.insert(
            "jump".to_string(),
            ActionDef {
                name: "jump".to_string(),
                action_type: ActionType::Button,
                value_type: ActionValueType::from_action_type(ActionType::Button),
                action_id,
            },
        );
        action_map.bindings.insert(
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
        map_set.maps.insert("gameplay".to_string(), action_map);

        let mut prev_values: HashMap<ActionId, ActionValue> = HashMap::default();
        prev_values.insert(action_id, ActionValue::Bool(true));

        let raw = RawDeviceState::new();
        let mut log = IntentLog::new(16);
        let mut accessibility = AccessibilityState::new(AccessibilityConfig::default());

        resolve_bindings(
            &map_set,
            &["gameplay"],
            &raw,
            &interner,
            &mut log,
            &mut accessibility,
            3.0,
            3,
            &mut prev_values,
            &mut Vec::new(),
            &mut HashMap::default(),
            1.0 / 60.0,
        );

        assert!(log.was_released_this_frame(action_id, 3, None));
    }
