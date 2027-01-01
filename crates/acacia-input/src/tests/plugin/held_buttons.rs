/// Gameplay under a menu that takes only the controls it binds.
fn menu_resource() -> InputState {
    let config = crate::config::InputConfig::from_asset_toml(
        r#"
[maps.Gameplay]
default = true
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
parts = { up = "Keyboard/KeyW", down = "Keyboard/KeyS", left = "Keyboard/KeyA", right = "Keyboard/KeyD" }
[maps.Gameplay.actions.Lean]
type = "Button"
[[maps.Gameplay.actions.Lean.bindings]]
path = "Gamepad/LeftStickX"
interaction = "Threshold(press=0.5, release=0.25)"
[maps.Menu.actions.Confirm]
type = "Button"
[[maps.Menu.actions.Confirm.bindings]]
path = "Keyboard/Space"
"#,
    )
    .unwrap();
    crate::tests::resource_from_asset(&config).unwrap()
}

fn open_menu(input: &mut InputState, blocking: crate::InputBlocking) -> u32 {
    input
        .primary_mut()
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "Menu".into(),
            priority: 0,
            map: "Menu".into(),
            blocking,
        })
        .expect("input context should fit")
        .id
}

fn close_menu(input: &mut InputState, menu: u32) {
    input.primary_mut().context_stack.pop(menu).unwrap();
}

fn is_pressed(input: &InputState, action: &str) -> bool {
    let action = input.action_maps.action_id(action).unwrap();
    input.primary().intent_log.is_pressed(action)
}

fn press(path: &'static str) -> QueuedInputEvent {
    make_event(path, InputValue::Button(true))
}

fn release(path: &'static str) -> QueuedInputEvent {
    make_event(path, InputValue::Button(false))
}

#[test]
fn the_press_that_closes_a_menu_starts_no_gameplay_action() {
    for blocking in [crate::InputBlocking::BoundControls, crate::InputBlocking::All] {
        let mut input = menu_resource();
        let menu = open_menu(&mut input, blocking);
        poll_button_events(&mut input, vec![press("Keyboard/Space")]);
        assert!(is_pressed(&input, "Menu/Confirm"));

        close_menu(&mut input, menu);
        poll_button_events(&mut input, vec![]);
        assert_eq!(
            button_phases(&input),
            vec![crate::ActionPhase::Canceled],
            "only the confirm ends"
        );
        poll_button_events(&mut input, vec![]);
        assert!(!is_pressed(&input, "Gameplay/Jump"));

        poll_button_events(&mut input, vec![release("Keyboard/Space")]);
        assert!(button_phases(&input).is_empty(), "the unseen press ends unseen");
        poll_button_events(&mut input, vec![press("Keyboard/Space")]);
        assert!(is_pressed(&input, "Gameplay/Jump"));
    }
}

#[test]
fn the_press_that_opens_a_menu_confirms_nothing_in_it() {
    let mut input = menu_resource();
    poll_button_events(&mut input, vec![press("Keyboard/Space")]);
    assert!(is_pressed(&input, "Gameplay/Jump"));

    open_menu(&mut input, crate::InputBlocking::BoundControls);
    poll_button_events(&mut input, vec![]);
    assert!(!is_pressed(&input, "Gameplay/Jump"));
    assert!(!is_pressed(&input, "Menu/Confirm"));

    poll_button_events(&mut input, vec![release("Keyboard/Space"), press("Keyboard/Space")]);
    assert!(
        is_pressed(&input, "Menu/Confirm"),
        "a release and a press in one poll are a new press"
    );
}

#[test]
fn another_control_of_the_action_starts_it_while_the_first_is_still_held() {
    let mut input = menu_resource();
    let menu = open_menu(&mut input, crate::InputBlocking::All);
    poll_button_events(&mut input, vec![press("Keyboard/Space")]);
    close_menu(&mut input, menu);
    poll_button_events(&mut input, vec![press("Keyboard/Enter")]);
    assert!(is_pressed(&input, "Gameplay/Jump"));

    poll_button_events(&mut input, vec![release("Keyboard/Enter")]);
    assert!(!is_pressed(&input, "Gameplay/Jump"), "Space was pressed for the menu");
}

#[test]
fn a_press_in_the_poll_that_closes_a_menu_is_a_new_press() {
    let mut input = menu_resource();
    let menu = open_menu(&mut input, crate::InputBlocking::All);
    poll_button_events(&mut input, vec![]);
    close_menu(&mut input, menu);
    poll_button_events(&mut input, vec![press("Keyboard/Space")]);
    assert!(is_pressed(&input, "Gameplay/Jump"));
}

#[test]
fn held_directions_move_again_as_soon_as_the_menu_closes() {
    let mut input = menu_resource();
    let movement = input.action_maps.action_id("Gameplay/Move").unwrap();
    let menu = open_menu(&mut input, crate::InputBlocking::All);
    poll_button_events(&mut input, vec![press("Keyboard/KeyD")]);
    assert!(!is_pressed(&input, "Gameplay/Move"));
    close_menu(&mut input, menu);
    poll_button_events(&mut input, vec![]);
    assert_eq!(
        input.primary().intent_log.current_value(movement),
        InputValue::Vector2(Vector2::new(1.0, 0.0))
    );
}

#[test]
fn a_threshold_decides_which_held_axis_was_pressed() {
    let lean = |value| make_event("Gamepad/LeftStickX", InputValue::Axis(value));
    let started = |input: &InputState| button_phases(input).contains(&crate::ActionPhase::Started);
    for (held, starts) in [(0.25, true), (0.75, false)] {
        let mut input = menu_resource();
        let menu = open_menu(&mut input, crate::InputBlocking::All);
        poll_button_events(&mut input, vec![lean(held)]);
        close_menu(&mut input, menu);
        poll_button_events(&mut input, vec![]);
        assert!(!started(&input));
        poll_button_events(&mut input, vec![lean(1.0)]);
        assert_eq!(started(&input), starts, "resting at {held}");
        poll_button_events(&mut input, vec![lean(0.375)]);
        poll_button_events(&mut input, vec![lean(1.0)]);
        assert!(!started(&input), "above the release point nothing lets go");
        poll_button_events(&mut input, vec![lean(0.25)]);
        poll_button_events(&mut input, vec![lean(1.0)]);
        assert!(started(&input));
    }
}

#[test]
fn a_button_held_through_another_scheme_needs_a_new_press() {
    let mut input = menu_resource();
    for (name, requires) in [("KeyboardMouse", "Keyboard"), ("Gamepad", "Gamepad")] {
        input.action_maps.schemes.push(crate::mapping::ControlScheme {
            name: name.to_owned(),
            requires: vec![requires.to_owned()],
            default: name == "KeyboardMouse",
        });
    }
    let jump = input.action_maps.action_id("Gameplay/Jump").unwrap();
    for binding in input.action_maps.maps.get_mut("Gameplay").unwrap().bindings.get_mut(&jump).unwrap() {
        binding.scheme = "KeyboardMouse".to_owned();
    }
    poll_button_events(&mut input, vec![press("Keyboard/Space")]);
    assert!(is_pressed(&input, "Gameplay/Jump"));
    poll_button_events(&mut input, vec![press("Gamepad/South")]);
    assert!(!is_pressed(&input, "Gameplay/Jump"));
    poll_button_events(&mut input, vec![press("Keyboard/KeyD")]);
    assert_eq!(input.primary().active_scheme.as_deref(), Some("KeyboardMouse"));
    assert!(!is_pressed(&input, "Gameplay/Jump"));
    poll_button_events(&mut input, vec![release("Keyboard/Space")]);
    poll_button_events(&mut input, vec![press("Keyboard/Space")]);
    assert!(is_pressed(&input, "Gameplay/Jump"));
}

#[test]
fn a_provider_action_held_while_its_map_was_inactive_needs_a_new_press() {
    let (mut input, _, steam) = action_mode_fixture();
    let user = input.add_user().unwrap();
    input.pair(user, InputDeviceId(30)).unwrap();
    let submit = input.action_maps.action_id("Menu/Submit").unwrap();
    write_action(&steam, user, submit, InputValue::Button(true));
    input.poll_tick(0.125).unwrap();
    input
        .user_mut(user)
        .unwrap()
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "Menu".into(),
            priority: 0,
            map: "Menu".into(),
            blocking: crate::InputBlocking::All,
        })
        .unwrap();
    input.poll_tick(0.125).unwrap();
    assert!(!input.user(user).unwrap().intent_log.is_pressed(submit));
    write_action(&steam, user, submit, InputValue::Button(false));
    input.poll_tick(0.125).unwrap();
    write_action(&steam, user, submit, InputValue::Button(true));
    input.poll_tick(0.125).unwrap();
    assert!(input.user(user).unwrap().intent_log.is_pressed(submit));
}
