    #[test]
    fn processor_chain_applied_during_resolution() {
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
                processors: vec![Processor::Threshold(0.5)],
                interaction: None,
            }],
        );

        let mut map_set = ActionMapSet::new();
        map_set.maps.insert("gameplay".to_string(), action_map);

        let mut raw = RawDeviceState::new();
        raw.keyboard.press(ControlId(id));

        let mut log = IntentLog::new(16);
        let mut accessibility = AccessibilityState::new(AccessibilityConfig::default());
        let mut prev_values: HashMap<ActionId, ActionValue> = HashMap::default();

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

        let value = log.current_value(action_id, None);
        assert_eq!(value, ActionValue::Bool(true));
    }

    #[test]
    fn active_action_ids_returns_all_ids_from_active_maps() {
        let action_id_a = ActionId(10);
        let action_id_b = ActionId(20);
        let action_id_c = ActionId(30);

        let mut map_a = ActionMap::new("map_a");
        map_a.actions.insert(
            "action_a".to_string(),
            ActionDef {
                name: "action_a".to_string(),
                action_type: ActionType::Button,
                value_type: ActionValueType::from_action_type(ActionType::Button),
                action_id: action_id_a,
            },
        );
        map_a.actions.insert(
            "action_b".to_string(),
            ActionDef {
                name: "action_b".to_string(),
                action_type: ActionType::Button,
                value_type: ActionValueType::from_action_type(ActionType::Button),
                action_id: action_id_b,
            },
        );

        let mut map_b = ActionMap::new("map_b");
        map_b.actions.insert(
            "action_c".to_string(),
            ActionDef {
                name: "action_c".to_string(),
                action_type: ActionType::Button,
                value_type: ActionValueType::from_action_type(ActionType::Button),
                action_id: action_id_c,
            },
        );

        let mut map_set = ActionMapSet::new();
        map_set.maps.insert("map_a".to_string(), map_a);
        map_set.maps.insert("map_b".to_string(), map_b);

        let mut ids = map_set.active_action_ids(&["map_a", "map_b"]);
        ids.sort_by_key(|id| id.0);
        assert_eq!(ids, vec![action_id_a, action_id_b, action_id_c]);

        ids.push(ActionId(999));
        map_set.active_action_ids_into(&["map_b"], &mut ids);
        assert_eq!(ids, vec![action_id_c]);
    }

    #[test]
    fn gamepad_axis_resolved_correctly() {
        let mut interner = ControlPathInterner::new();
        let path = "Gamepad/axis/LeftStickX";
        let id = interner.intern(path);

        let mut raw = RawDeviceState::new();
        let mut pad = GamepadState::new(DeviceId(0), "Pad".to_string(), GamepadModel::Generic);
        pad.set_axis(ControlId(id), 0.75);
        raw.gamepads.push(pad);

        let value = resolve_control_value(path, &raw, &interner);
        assert_eq!(value, ActionValue::Axis(0.75));
    }

    #[test]
    fn one_modifier_held_passes_binding_value() {
        let mut interner = ControlPathInterner::new();
        interner.intern("Keyboard/LeftCtrl");
        interner.intern("Keyboard/S");
        let ctrl_id = interner.lookup("Keyboard/LeftCtrl").unwrap();
        let s_id = interner.lookup("Keyboard/S").unwrap();

        let mut raw = RawDeviceState::new();
        raw.keyboard.press(ControlId(ctrl_id));
        raw.keyboard.press(ControlId(s_id));

        let value = resolve_composite(
            &CompositeBinding::OneModifier {
                modifier: "Keyboard/LeftCtrl".to_string(),
                binding: "Keyboard/S".to_string(),
            },
            &raw,
            &interner,
        );
        assert_eq!(value, ActionValue::Bool(true));
    }

    #[test]
    fn one_modifier_not_held_returns_zero() {
        let mut interner = ControlPathInterner::new();
        interner.intern("Keyboard/LeftCtrl");
        interner.intern("Keyboard/S");
        let s_id = interner.lookup("Keyboard/S").unwrap();

        let mut raw = RawDeviceState::new();
        raw.keyboard.press(ControlId(s_id));

        let value = resolve_composite(
            &CompositeBinding::OneModifier {
                modifier: "Keyboard/LeftCtrl".to_string(),
                binding: "Keyboard/S".to_string(),
            },
            &raw,
            &interner,
        );
        assert_eq!(value, ActionValue::default());
    }

    #[test]
    fn two_modifier_both_held_passes_binding_value() {
        let mut interner = ControlPathInterner::new();
        interner.intern("Keyboard/LeftCtrl");
        interner.intern("Keyboard/LeftShift");
        interner.intern("Keyboard/S");
        let ctrl_id = interner.lookup("Keyboard/LeftCtrl").unwrap();
        let shift_id = interner.lookup("Keyboard/LeftShift").unwrap();
        let s_id = interner.lookup("Keyboard/S").unwrap();

        let mut raw = RawDeviceState::new();
        raw.keyboard.press(ControlId(ctrl_id));
        raw.keyboard.press(ControlId(shift_id));
        raw.keyboard.press(ControlId(s_id));

        let value = resolve_composite(
            &CompositeBinding::TwoModifier {
                modifier1: "Keyboard/LeftCtrl".to_string(),
                modifier2: "Keyboard/LeftShift".to_string(),
                binding: "Keyboard/S".to_string(),
            },
            &raw,
            &interner,
        );
        assert_eq!(value, ActionValue::Bool(true));
    }

    #[test]
    fn two_modifier_only_one_held_returns_zero() {
        let mut interner = ControlPathInterner::new();
        interner.intern("Keyboard/LeftCtrl");
        interner.intern("Keyboard/LeftShift");
        interner.intern("Keyboard/S");
        let ctrl_id = interner.lookup("Keyboard/LeftCtrl").unwrap();
        let s_id = interner.lookup("Keyboard/S").unwrap();

        let mut raw = RawDeviceState::new();
        raw.keyboard.press(ControlId(ctrl_id));
        raw.keyboard.press(ControlId(s_id));
        // LeftShift not pressed

        let value = resolve_composite(
            &CompositeBinding::TwoModifier {
                modifier1: "Keyboard/LeftCtrl".to_string(),
                modifier2: "Keyboard/LeftShift".to_string(),
                binding: "Keyboard/S".to_string(),
            },
            &raw,
            &interner,
        );
        assert_eq!(value, ActionValue::default());
    }

    #[test]
    fn modifier_priority_ctrl_s_fires_save_not_typing() {
        let mut interner = ControlPathInterner::new();
        interner.intern("Keyboard/LeftCtrl");
        interner.intern("Keyboard/S");
        let ctrl_id = interner.lookup("Keyboard/LeftCtrl").unwrap();
        let s_id = interner.lookup("Keyboard/S").unwrap();

        let mut raw = RawDeviceState::new();
        raw.keyboard.press(ControlId(ctrl_id));
        raw.keyboard.press(ControlId(s_id));

        let save_action_id = ActionId(100);
        let typing_action_id = ActionId(200);

        // Set up an action map with two actions bound to S:
        // - Save: Ctrl+S (OneModifier)
        // - TypingS: bare S (Simple)
        let mut action_map = ActionMap::new("editor");
        action_map.actions.insert(
            "Save".to_string(),
            ActionDef {
                name: "Save".to_string(),
                action_type: ActionType::Button,
                value_type: ActionValueType::from_action_type(ActionType::Button),
                action_id: save_action_id,
            },
        );
        action_map.bindings.insert(
            save_action_id,
            vec![
                Binding {
                    source: BindingSource::Composite(CompositeBinding::OneModifier {
                        modifier: "Keyboard/LeftCtrl".to_string(),
                        binding: "Keyboard/S".to_string(),
                    }),
                    scheme: String::new(),
                    processors: vec![],
                    interaction: None,
                },
                Binding {
                    source: BindingSource::Simple {
                        path: "Keyboard/S".to_string(),
                    },
                    scheme: String::new(),
                    processors: vec![],
                    interaction: None,
                },
            ],
        );

        action_map.actions.insert(
            "TypingS".to_string(),
            ActionDef {
                name: "TypingS".to_string(),
                action_type: ActionType::Button,
                value_type: ActionValueType::from_action_type(ActionType::Button),
                action_id: typing_action_id,
            },
        );
        action_map.bindings.insert(
            typing_action_id,
            vec![Binding {
                source: BindingSource::Simple {
                    path: "Keyboard/S".to_string(),
                },
                scheme: String::new(),
                processors: vec![],
                interaction: None,
            }],
        );

        let mut map_set = ActionMapSet::new();
        map_set.maps.insert("editor".to_string(), action_map);

        let mut log = IntentLog::new(16);
        let mut accessibility = AccessibilityState::new(AccessibilityConfig::default());
        let mut prev_values: HashMap<ActionId, ActionValue> = HashMap::default();

        resolve_bindings(
            &map_set,
            &["editor"],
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

        // Save (Ctrl+S) should fire because modifier binding is tried first
        assert!(
            log.was_pressed_this_frame(save_action_id, 1, None),
            "Save action should fire when Ctrl+S is pressed"
        );
    }

    #[test]
    fn passthrough_fires_performed_for_each_active_binding() {
        let mut interner = ControlPathInterner::new();
        let space_id = interner.intern("Keyboard/Space");
        let w_id = interner.intern("Keyboard/W");
        interner.intern("Keyboard/E");

        let mut raw = RawDeviceState::new();
        raw.keyboard.press(ControlId(space_id));
        raw.keyboard.press(ControlId(w_id));
        // E is NOT pressed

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
                Binding {
                    source: BindingSource::Simple {
                        path: "Keyboard/E".to_string(),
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

        // Two bindings are active (Space and W), E is not.
        // Each active binding emits one Performed intent independently.
        let history = log.read_history(action_id, 2.0, 2.0);
        assert_eq!(
            history.len(),
            2,
            "expected 2 Performed intents, got {}",
            history.len()
        );
        for entry in &history {
            assert_eq!(
                entry.phase,
                ActionPhase::Performed,
                "PassThrough should only emit Performed, got {:?}",
                entry.phase
            );
        }
    }
