fn blocking_resource(menu: &str) -> InputState {
    let config = crate::config::InputConfig::from_asset_toml(&format!(
        r#"
[maps.Gameplay.actions.Jump]
type = "Button"
[[maps.Gameplay.actions.Jump.bindings]]
path = "Keyboard/Space"
[[maps.Gameplay.actions.Jump.bindings]]
path = "Keyboard/Enter"
[maps.Gameplay.actions.Move]
type = "Vector2"
[[maps.Gameplay.actions.Move.bindings]]
composite = "Directions"
parts = {{ up = "Keyboard/KeyW", down = "Keyboard/KeyS", left = "Keyboard/KeyA", right = "Keyboard/KeyD" }}
[maps.Menu.actions.Submit]
type = "Button"
[[maps.Menu.actions.Submit.bindings]]
path = "{menu}"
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

#[test]
fn bound_controls_blocking_hides_only_shared_controls() {
    let mut input = blocking_resource("Keyboard/Space");
    input
        .primary_mut()
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "Menu".into(),
            priority: 10,
            map: "Menu".into(),
            blocking: crate::InputBlocking::BoundControls,
        })
        .expect("input context should fit");
    let jump = input.action_maps.action_id("Gameplay/Jump").unwrap();
    let submit = input.action_maps.action_id("Menu/Submit").unwrap();
    input.drive_keyboard_held(&["Space"]);
    input.resolve_current_raw_state(0.125);
    assert!(input.primary().intent_log.is_pressed(submit));
    assert!(!input.primary().intent_log.is_pressed(jump));
    input.drive_keyboard_held(&["Space", "Enter"]);
    input.resolve_current_raw_state(0.125);
    assert!(input.primary().intent_log.is_pressed(jump));
}

#[test]
fn blocking_masks_individual_composite_parts_before_processors() {
    let mut input = blocking_resource("Keyboard/KeyW");
    input
        .primary_mut()
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "Menu".into(),
            priority: 10,
            map: "Menu".into(),
            blocking: crate::InputBlocking::BoundControls,
        })
        .expect("input context should fit");
    let movement = input.action_maps.action_id("Gameplay/Move").unwrap();
    input.drive_keyboard_held(&["KeyW", "KeyD"]);
    input.resolve_current_raw_state(0.125);
    assert_eq!(
        input.primary().intent_log.current_value(movement),
        InputValue::Vector2(Vector2::new(1.0, 0.0))
    );
}

#[test]
fn all_blocking_hides_every_lower_action_at_equal_priority() {
    let mut input = blocking_resource("Keyboard/Space");
    input
        .primary_mut()
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "Menu".into(),
            priority: 0,
            map: "Menu".into(),
            blocking: crate::InputBlocking::All,
        })
        .expect("input context should fit");
    let jump = input.action_maps.action_id("Gameplay/Jump").unwrap();
    let movement = input.action_maps.action_id("Gameplay/Move").unwrap();
    let submit = input.action_maps.action_id("Menu/Submit").unwrap();
    input.drive_keyboard_held(&["Space", "Enter", "KeyW"]);
    input.resolve_current_raw_state(0.125);
    assert!(input.primary().intent_log.is_pressed(submit));
    assert!(!input.primary().intent_log.is_pressed(jump));
    assert!(!input.primary().intent_log.is_pressed(movement));
}

#[test]
fn bound_blocking_cancels_only_latches_from_that_control() {
    for mode in [
        crate::types::AccessibilityMode::Toggle,
        crate::types::AccessibilityMode::TapToHold,
    ] {
        for source in ["Space", "Enter"] {
            let mut input = blocking_resource("Keyboard/Space");
            let jump = input.action_maps.maps["Gameplay"].actions["Jump"].action_id;
            input.primary_mut().accessibility.set_mode(jump, mode);
            input.drive_keyboard_held(&[source]);
            input.resolve_current_raw_state(0.125);
            input.drive_keyboard_held::<&str>(&[]);
            input.resolve_current_raw_state(0.125);
            assert!(input.primary().intent_log.is_pressed(jump));
            input
                .primary_mut()
                .context_stack
                .push(crate::InputContextDescriptor {
                    name: "Menu".into(),
                    priority: 10,
                    map: "Menu".into(),
                    blocking: crate::InputBlocking::BoundControls,
                })
                .expect("input context should fit");
            input.resolve_current_raw_state(0.125);
            assert_eq!(
                input.primary().intent_log.is_pressed(jump),
                source == "Enter",
                "{mode:?} from {source}"
            );
            let phases: Vec<_> = input
                .primary()
                .pending_action_events
                .iter()
                .filter(|event| event.action_id == jump)
                .map(|event| event.phase)
                .collect();
            if source == "Space" {
                assert_eq!(phases, vec![crate::ActionPhase::Canceled]);
            } else {
                assert!(phases.is_empty());
            }
        }
    }
}

#[test]
fn bound_blocking_clears_passthrough_with_an_idle_alternative() {
    let mut input = blocking_resource("Keyboard/Space");
    let map = input.action_maps.maps.get_mut("Gameplay").unwrap();
    let jump = map.actions.get_mut("Jump").unwrap();
    jump.action_type = crate::ActionType::PassThrough;
    let jump = jump.action_id;
    input.drive_keyboard_held(&["Space"]);
    input.resolve_current_raw_state(0.125);
    assert!(input.primary().intent_log.is_pressed(jump));
    input
        .primary_mut()
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "Menu".into(),
            priority: 10,
            map: "Menu".into(),
            blocking: crate::InputBlocking::BoundControls,
        })
        .expect("input context should fit");
    input.resolve_current_raw_state(0.125);
    assert!(!input.primary().intent_log.is_pressed(jump));
    let phases: Vec<_> = input
        .primary()
        .pending_action_events
        .iter()
        .filter(|event| event.action_id == jump)
        .map(|event| event.phase)
        .collect();
    assert_eq!(phases, vec![crate::ActionPhase::Canceled]);
    input.resolve_current_raw_state(0.125);
    assert!(!input
        .primary()
        .pending_action_events
        .iter()
        .any(|event| event.action_id == jump));
}

#[test]
fn blocking_a_tap_cancels_instead_of_performing_a_release() {
    let mut input = blocking_resource("Keyboard/Space");
    let map = input.action_maps.maps.get_mut("Gameplay").unwrap();
    let jump = map.actions["Jump"].action_id;
    for binding in map.bindings.get_mut(&jump).unwrap() {
        binding.interaction = Some(crate::interaction::parse_interaction("Tap(1.0)").unwrap());
    }
    input.drive_keyboard_held(&["Space"]);
    input.resolve_current_raw_state(0.125);
    input
        .primary_mut()
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "Menu".into(),
            priority: 10,
            map: "Menu".into(),
            blocking: crate::InputBlocking::BoundControls,
        })
        .expect("input context should fit");
    input.resolve_current_raw_state(0.125);
    let phases: Vec<_> = input
        .primary()
        .pending_action_events
        .iter()
        .filter(|event| event.action_id == jump)
        .map(|event| event.phase)
        .collect();
    assert_eq!(phases, vec![crate::ActionPhase::Canceled]);
}

#[test]
fn fully_blocked_composites_do_not_reactuate_a_latch_through_processors() {
    let mut input = blocking_resource("Keyboard/Space");
    let jump = input.action_maps.maps["Gameplay"].actions["Jump"].action_id;
    {
        let map = input.action_maps.maps.get_mut("Gameplay").unwrap();
        map.actions.get_mut("Jump").unwrap().action_type = crate::ActionType::Axis;
        map.actions.get_mut("Jump").unwrap().value_type = crate::InputValueKind::Axis;
        let binding = &mut map.bindings.get_mut(&jump).unwrap()[0];
        binding.source =
            crate::mapping::BindingSource::Composite(crate::mapping::CompositeBinding::TwoKey {
                negative: "Keyboard/KeyA".into(),
                positive: "Keyboard/Space".into(),
            });
        binding.processors = vec![crate::processor::Processor::Curve(acacia_curve::Curve::from_pairs([
            (0.0, 1.0),
            (1.0, 1.0),
        ]).unwrap())];
    }
    {
        let menu = input.action_maps.maps.get_mut("Menu").unwrap();
        let submit = menu.actions["Submit"].action_id;
        let mut binding = menu.bindings[&submit][0].clone();
        binding.source = crate::mapping::BindingSource::Simple {
            path: "Keyboard/KeyA".into(),
        };
        menu.bindings.get_mut(&submit).unwrap().push(binding);
    }
    input
        .primary_mut()
        .accessibility
        .set_mode(jump, crate::types::AccessibilityMode::Toggle);
    input.drive_keyboard_held(&["Space"]);
    input.resolve_current_raw_state(0.125);
    assert!(input.primary().intent_log.is_pressed(jump));
    input
        .primary_mut()
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "Menu".into(),
            priority: 10,
            map: "Menu".into(),
            blocking: crate::InputBlocking::BoundControls,
        })
        .expect("input context should fit");
    input.resolve_current_raw_state(0.125);
    assert!(!input.primary().intent_log.is_pressed(jump));
}

#[test]
fn blocking_during_a_multitap_gap_resets_the_old_source_progress() {
    for press_with_context in [false, true] {
        let mut input = blocking_resource("Keyboard/Space");
        let map = input.action_maps.maps.get_mut("Gameplay").unwrap();
        let jump = map.actions["Jump"].action_id;
        for binding in map.bindings.get_mut(&jump).unwrap() {
            binding.interaction =
                Some(crate::interaction::parse_interaction("MultiTap(2, 1.0)").unwrap());
        }
        input.drive_keyboard_held(&["Space"]);
        input.resolve_current_raw_state(0.125);
        input.drive_keyboard_held::<&str>(&[]);
        input.resolve_current_raw_state(0.125);
        input
            .primary_mut()
            .context_stack
            .push(crate::InputContextDescriptor {
                name: "Menu".into(),
                priority: 10,
                map: "Menu".into(),
                blocking: crate::InputBlocking::BoundControls,
            })
            .expect("input context should fit");
        if !press_with_context {
            input.resolve_current_raw_state(0.125);
        }
        input.drive_keyboard_held(&["Enter"]);
        input.resolve_current_raw_state(0.125);
        input.drive_keyboard_held::<&str>(&[]);
        input.resolve_current_raw_state(0.125);
        assert!(!input
            .primary()
            .intent_log
            .was_performed_within(jump, input.time, 1.0));
        input.drive_keyboard_held(&["Enter"]);
        input.resolve_current_raw_state(0.125);
        input.drive_keyboard_held::<&str>(&[]);
        input.resolve_current_raw_state(0.125);
        assert!(input
            .primary()
            .intent_log
            .was_performed_within(jump, input.time, 1.0));
    }
}

#[test]
fn push_beyond_sixty_four_contexts_returns_an_error() {
    let descriptor = || crate::InputContextDescriptor {
        name: "Gameplay".into(),
        priority: 0,
        map: "Gameplay".into(),
        blocking: crate::InputBlocking::None,
    };
    let mut contexts = crate::ContextStack::new();
    for _ in 0..64 {
        contexts.push(descriptor()).unwrap();
    }
    assert_eq!(
        contexts.push(descriptor()).unwrap_err(),
        crate::InputContextError::Capacity
    );
    assert_eq!(contexts.len(), 64);
}

#[test]
fn text_capture_releases_keyboard_actions_but_not_the_keyboard() {
    let mut input = blocking_resource("Keyboard/Enter");
    let jump = input.action_maps.action_id("Gameplay/Jump").unwrap();
    let movement = input.action_maps.action_id("Gameplay/Move").unwrap();
    let space = ControlId(input.interner.intern("Keyboard/Space"));
    input.drive_keyboard_held(&["Space", "KeyD"]);
    input.resolve_current_raw_state(0.125);
    assert!(input.primary().intent_log.is_pressed(jump));

    input.set_gameplay_keys_blocked(true);
    input.drive_keyboard_held(&["Space", "KeyD"]);
    input.resolve_current_raw_state(0.125);
    assert!(
        !input.primary().intent_log.is_pressed(jump),
        "a held key drives no action while text is typed"
    );
    assert_eq!(
        input.primary().intent_log.current_value(movement),
        InputValue::Vector2(Vector2::ZERO)
    );
    assert!(
        input.raw_state.keyboard.is_held(space),
        "the keyboard itself still reads, for the text box"
    );

    input.set_gameplay_keys_blocked(false);
    input.drive_keyboard_held(&["Space", "KeyD"]);
    input.resolve_current_raw_state(0.125);
    assert!(
        !input.primary().intent_log.is_pressed(jump),
        "a button held since the text box needs a new press"
    );
    assert_eq!(
        input.primary().intent_log.current_value(movement),
        InputValue::Vector2(Vector2::new(1.0, 0.0))
    );

    input.drive_keyboard_held(&["KeyD"]);
    input.resolve_current_raw_state(0.125);
    input.drive_keyboard_held(&["Space", "KeyD"]);
    input.resolve_current_raw_state(0.125);
    assert!(input.primary().intent_log.is_pressed(jump));
}
