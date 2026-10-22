    #[test]
    fn passthrough_emits_no_started_or_canceled() {
        let mut interner = ControlPathInterner::new();
        let space_id = interner.intern("Keyboard/Space");

        let action_id = ActionId(1);
        let mut action_map = ActionMap::new("debug");
        action_map.actions.insert(
            "any".to_string(),
            ActionDef {
                name: "any".to_string(),
                action_type: ActionType::PassThrough,
                value_type: ActionValueType::from_action_type(ActionType::PassThrough),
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
        map_set.maps.insert("debug".to_string(), action_map);

        let mut log = IntentLog::new(16);
        let mut accessibility = AccessibilityState::new(AccessibilityConfig::default());
        let mut prev_values: HashMap<ActionId, ActionValue> = HashMap::default();

        // Frame 1: press Space -- should get Performed (not Started)
        let mut raw = RawDeviceState::new();
        raw.keyboard.press(ControlId(space_id));

        resolve_bindings(
            &map_set,
            &["debug"],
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

        let history = log.read_history(action_id, 2.0, 2.0);
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].phase, ActionPhase::Performed);

        // Frame 2: release Space -- should emit nothing (no Canceled)
        let raw2 = RawDeviceState::new();
        let mut log2 = IntentLog::new(16);

        resolve_bindings(
            &map_set,
            &["debug"],
            &raw2,
            &interner,
            &mut log2,
            &mut accessibility,
            2.0,
            2,
            &mut prev_values,
            &mut Vec::new(),
            &mut HashMap::default(),
            1.0 / 60.0,
        );

        let history2 = log2.read_history(action_id, 3.0, 2.0);
        assert!(
            history2.is_empty(),
            "PassThrough should not emit Canceled on release, got {} intents",
            history2.len()
        );
    }

    #[test]
    fn passthrough_inactive_bindings_do_not_fire() {
        let mut interner = ControlPathInterner::new();
        interner.intern("Keyboard/Space");
        interner.intern("Keyboard/W");

        // Nothing pressed
        let raw = RawDeviceState::new();

        let action_id = ActionId(1);
        let mut action_map = ActionMap::new("debug");
        action_map.actions.insert(
            "any".to_string(),
            ActionDef {
                name: "any".to_string(),
                action_type: ActionType::PassThrough,
                value_type: ActionValueType::from_action_type(ActionType::PassThrough),
                action_id,
            },
        );
        action_map.bindings.insert(
            action_id,
            vec![
                Binding {
                    source: BindingSource::Simple {
                        path: "Keyboard/Space".to_string(),
                    },
                    scheme: String::new(),
                    processors: vec![],
                    interaction: None,
                },
                Binding {
                    source: BindingSource::Simple {
                        path: "Keyboard/W".to_string(),
                    },
                    scheme: String::new(),
                    processors: vec![],
                    interaction: None,
                },
            ],
        );

        let mut map_set = ActionMapSet::new();
        map_set.maps.insert("debug".to_string(), action_map);

        let mut log = IntentLog::new(16);
        let mut accessibility = AccessibilityState::new(AccessibilityConfig::default());
        let mut prev_values: HashMap<ActionId, ActionValue> = HashMap::default();

        resolve_bindings(
            &map_set,
            &["debug"],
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

        let history = log.read_history(action_id, 2.0, 2.0);
        assert!(
            history.is_empty(),
            "no bindings active, expected no intents, got {}",
            history.len()
        );
    }

    #[test]
    fn resolve_touch_finger_position() {
        let interner = ControlPathInterner::new();
        let mut raw = RawDeviceState::new();
        raw.touch.touch_count = 1;
        raw.touch.fingers[0].position = [320.0, 480.0];
        raw.touch.fingers[0].phase = crate::raw::touch::TouchPhase::Began;
        let value = resolve_control_value("TouchScreen/Finger0/Position", &raw, &interner);
        assert_eq!(value, ActionValue::Vector2([320.0, 480.0]));
    }

    #[test]
    fn resolve_touch_finger_delta() {
        let interner = ControlPathInterner::new();
        let mut raw = RawDeviceState::new();
        raw.touch.fingers[0].delta = [10.0, -5.0];
        let value = resolve_control_value("TouchScreen/Finger0/Delta", &raw, &interner);
        assert_eq!(value, ActionValue::Vector2([10.0, -5.0]));
    }

    #[test]
    fn resolve_touch_finger_pressure() {
        let interner = ControlPathInterner::new();
        let mut raw = RawDeviceState::new();
        raw.touch.fingers[0].pressure = 0.75;
        let value = resolve_control_value("TouchScreen/Finger0/Pressure", &raw, &interner);
        assert_eq!(value, ActionValue::Axis(0.75));
    }

    #[test]
    fn resolve_touch_finger_phase() {
        let interner = ControlPathInterner::new();
        let mut raw = RawDeviceState::new();
        raw.touch.fingers[0].phase = crate::raw::touch::TouchPhase::Began;
        let value = resolve_control_value("TouchScreen/Finger0/Phase", &raw, &interner);
        assert_eq!(value, ActionValue::Axis(1.0));
    }

    #[test]
    fn resolve_touch_count() {
        let interner = ControlPathInterner::new();
        let mut raw = RawDeviceState::new();
        raw.touch.touch_count = 3;
        let value = resolve_control_value("TouchScreen/TouchCount", &raw, &interner);
        assert_eq!(value, ActionValue::Axis(3.0));
    }

    #[test]
    fn resolve_touch_primary_position() {
        let interner = ControlPathInterner::new();
        let mut raw = RawDeviceState::new();
        raw.touch.touch_count = 2;
        raw.touch.fingers[0].position = [100.0, 200.0];
        raw.touch.fingers[0].phase = crate::raw::touch::TouchPhase::Began;
        let value = resolve_control_value("TouchScreen/PrimaryPosition", &raw, &interner);
        assert_eq!(value, ActionValue::Vector2([100.0, 200.0]));
    }

    #[test]
    fn resolve_touch_out_of_range_finger_returns_default() {
        let interner = ControlPathInterner::new();
        let raw = RawDeviceState::new();
        let value = resolve_control_value("TouchScreen/Finger99/Position", &raw, &interner);
        assert_eq!(value, ActionValue::default());
    }

    #[test]
    fn resolve_touch_invalid_segment_returns_default() {
        let interner = ControlPathInterner::new();
        let raw = RawDeviceState::new();
        let value = resolve_control_value("TouchScreen/NotAFinger/Position", &raw, &interner);
        assert_eq!(value, ActionValue::default());
    }

    #[test]
    fn resolve_touch_unknown_two_segment_returns_default() {
        let interner = ControlPathInterner::new();
        let raw = RawDeviceState::new();
        let value = resolve_control_value("TouchScreen/UnknownControl", &raw, &interner);
        assert_eq!(value, ActionValue::default());
    }

    #[test]
    fn resolve_touch_second_finger() {
        let interner = ControlPathInterner::new();
        let mut raw = RawDeviceState::new();
        raw.touch.touch_count = 2;
        raw.touch.fingers[1].position = [500.0, 600.0];
        let value = resolve_control_value("TouchScreen/Finger1/Position", &raw, &interner);
        assert_eq!(value, ActionValue::Vector2([500.0, 600.0]));
    }
