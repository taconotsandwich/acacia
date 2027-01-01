fn u8_reader(input: &mut InputState, map: crate::MapId) -> u64 {
    input
        .allocate_fixed_reader(input.primary_user(), map, None)
        .unwrap()
}

fn u8_read(
    input: &mut InputState,
    reader: &mut u64,
    action: ActionId,
    tick: u64,
) -> U8TestSample {
    let mut world = acacia_ecs::World::new();
    let mut fixed = acacia_ecs::FixedTimestep::new();
    fixed.tick_count = tick;
    world.insert_resource(fixed);
    world.insert_resource(std::mem::take(input).into_input());
    let prepared = crate::fixed::prepare_world_frame(&world, *reader).unwrap();
    let sample = prepared
        .frame
        .actions
        .iter()
        .find(|sample| sample.action == action)
        .unwrap();
    let result = U8TestSample {
        value: sample.value.clone(),
        is_pressed: sample.button.is_pressed,
        was_pressed: sample.button.was_pressed,
        was_released: sample.button.was_released,
        press_count: sample.button.press_count,
        tick: prepared.frame.tick,
        overrun: prepared.frame.overrun,
    };
    InputState::of_mut(&mut world.resource_mut::<Input>())
        .commit_fixed_frame(prepared)
        .unwrap();
    *input = InputState::from_input(world.remove_resource::<Input>().unwrap());
    result
}

#[derive(Debug)]
struct U8TestSample {
    value: InputValue,
    is_pressed: bool,
    was_pressed: bool,
    was_released: bool,
    press_count: u32,
    tick: u32,
    overrun: bool,
}

fn u8_resource() -> InputState {
    u4_resource(
        r#"
[maps.Gameplay]
default=true
[maps.Gameplay.actions.Jump]
type="Button"
[[maps.Gameplay.actions.Jump.bindings]]
path="Keyboard/Space"
[maps.Gameplay.actions.Look]
type="Vector2"
[[maps.Gameplay.actions.Look.bindings]]
path="Mouse/Delta"
[maps.Menu.actions.Submit]
type="Button"
[[maps.Menu.actions.Submit.bindings]]
path="Keyboard/Enter"
"#,
    )
}

#[test]
fn press_between_fixed_steps_is_seen_by_exactly_one_sample() {
    let mut input = u8_resource();
    let jump = input.action_maps.maps["Gameplay"].actions["Jump"].action_id;
    let map = input.action_maps.maps["Gameplay"].map_id;
    let mut reader = u8_reader(&mut input, map);
    poll_button_events(
        &mut input,
        vec![
            make_event("Keyboard/Space", InputValue::Button(true)),
            make_event("Keyboard/Space", InputValue::Button(false)),
        ],
    );
    let first = u8_read(&mut input, &mut reader, jump, 10);
    assert!(first.was_pressed && first.was_released);
    assert!(!first.is_pressed);
    assert_eq!(first.press_count, 1);
    let second = u8_read(&mut input, &mut reader, jump, 11);
    assert!(!second.was_pressed && !second.was_released);
    assert_eq!(second.press_count, 0);
}

#[test]
fn mouse_delta_sums_across_frames_until_sampled() {
    let mut input = u8_resource();
    let look = input.action_maps.maps["Gameplay"].actions["Look"].action_id;
    let map = input.action_maps.maps["Gameplay"].map_id;
    let mut reader = u8_reader(&mut input, map);
    poll_button_events(
        &mut input,
        vec![make_event("Mouse/Delta", InputValue::Vector2(Vector2::new(1.0, 2.0)))],
    );
    poll_button_events(
        &mut input,
        vec![make_event("Mouse/Delta", InputValue::Vector2(Vector2::new(3.0, -1.0)))],
    );
    let first = u8_read(&mut input, &mut reader, look, 10);
    assert_eq!(first.value, InputValue::Vector2(Vector2::new(4.0, 1.0)));
    let second = u8_read(&mut input, &mut reader, look, 11);
    assert_eq!(second.value, InputValue::Vector2(Vector2::ZERO));
}

#[test]
fn blocked_map_gives_neutral_frames_and_reports_the_release() {
    let mut input = u8_resource();
    let jump = input.action_maps.maps["Gameplay"].actions["Jump"].action_id;
    let map = input.action_maps.maps["Gameplay"].map_id;
    let mut reader = u8_reader(&mut input, map);
    poll_button_events(
        &mut input,
        vec![make_event("Keyboard/Space", InputValue::Button(true))],
    );
    assert!(u8_read(&mut input, &mut reader, jump, 1).is_pressed);
    input
        .primary_mut()
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "Menu".into(),
            map: "Menu".into(),
            priority: 10,
            blocking: crate::InputBlocking::All,
        })
        .unwrap();
    poll_button_events(&mut input, vec![]);
    let blocked = u8_read(&mut input, &mut reader, jump, 2);
    assert!(!blocked.is_pressed && !blocked.was_pressed);
    assert!(blocked.was_released);
    assert_eq!(blocked.value, InputValue::Button(false));
    let next = u8_read(&mut input, &mut reader, jump, 3);
    assert!(!next.was_released);
}

#[test]
fn frame_tick_is_the_fixed_step_number() {
    let mut input = u8_resource();
    let jump = input.action_maps.maps["Gameplay"].actions["Jump"].action_id;
    let map = input.action_maps.maps["Gameplay"].map_id;
    let mut reader = u8_reader(&mut input, map);
    poll_button_events(
        &mut input,
        vec![make_event("Keyboard/Space", InputValue::Button(true))],
    );
    let frame = u8_read(&mut input, &mut reader, jump, u64::from(u32::MAX) + 3);
    assert_eq!(frame.tick, 2);
}

#[test]
fn fixed_readers_are_independent_and_report_history_overrun() {
    let mut input = u8_resource();
    let jump = input.action_maps.maps["Gameplay"].actions["Jump"].action_id;
    let map = input.action_maps.maps["Gameplay"].map_id;
    let mut first = u8_reader(&mut input, map);
    let mut second = u8_reader(&mut input, map);
    poll_button_events(
        &mut input,
        vec![make_event("Keyboard/Space", InputValue::Button(true))],
    );
    assert!(u8_read(&mut input, &mut first, jump, 1).was_pressed);
    assert!(u8_read(&mut input, &mut second, jump, 1).was_pressed);
    assert!(!u8_read(&mut input, &mut first, jump, 2).was_pressed);
    for _ in 0..61 {
        input.poll_tick(0.01).unwrap();
    }
    assert!(u8_read(&mut input, &mut second, jump, 63).overrun);
    assert!(!u8_read(&mut input, &mut second, jump, 64).overrun);
    assert!(input.release_fixed_reader(first));
    assert!(!input.release_fixed_reader(first));
    assert!(input.has_fixed_readers());
    assert!(input.release_fixed_reader(second));
    assert!(!input.has_fixed_readers());
}

#[test]
fn an_idle_absolute_binding_does_not_erase_unread_mouse_delta() {
    let mut input = u4_resource(
        r#"
[maps.Gameplay]
default=true
[maps.Gameplay.actions.Look]
type="Vector2"
[[maps.Gameplay.actions.Look.bindings]]
path="Gamepad/LeftStick"
[[maps.Gameplay.actions.Look.bindings]]
path="Mouse/Delta"
"#,
    );
    let look = input.action_maps.maps["Gameplay"].actions["Look"].action_id;
    let map = input.action_maps.maps["Gameplay"].map_id;
    let mut reader = u8_reader(&mut input, map);
    poll_button_events(
        &mut input,
        vec![make_event("Mouse/Delta", InputValue::Vector2(Vector2::new(3.0, 2.0)))],
    );
    poll_button_events(&mut input, vec![]);
    assert_eq!(
        u8_read(&mut input, &mut reader, look, 1).value,
        InputValue::Vector2(Vector2::new(3.0, 2.0))
    );
    assert_eq!(
        u8_read(&mut input, &mut reader, look, 2).value,
        InputValue::Vector2(Vector2::ZERO)
    );
}

#[test]
fn modifier_alias_delta_and_scaled_stick_values_accumulate_as_deltas() {
    let mut input = u4_resource(
        r#"
[maps.Gameplay]
default=true
[maps.Gameplay.actions.Look]
type="Vector2"
[[maps.Gameplay.actions.Look.bindings]]
composite="OneModifier"
parts={modifier="Keyboard/Shift",binding="Mouse/axis/Delta"}
"#,
    );
    let look = input.action_maps.maps["Gameplay"].actions["Look"].action_id;
    let map = input.action_maps.maps["Gameplay"].map_id;
    let mut reader = u8_reader(&mut input, map);
    poll_button_events(
        &mut input,
        vec![
            make_event("Keyboard/Shift", InputValue::Button(true)),
            make_event("Mouse/Delta", InputValue::Vector2(Vector2::new(2.0, 1.0))),
        ],
    );
    assert_eq!(
        u8_read(&mut input, &mut reader, look, 1).value,
        InputValue::Vector2(Vector2::new(2.0, 1.0))
    );
    assert_eq!(
        u8_read(&mut input, &mut reader, look, 2).value,
        InputValue::Vector2(Vector2::ZERO)
    );
    let mut input = u4_resource(
        r#"
[maps.Gameplay]
default=true
[maps.Gameplay.actions.Look]
type="Vector2"
[[maps.Gameplay.actions.Look.bindings]]
path="Gamepad/LeftStick"
processors=["ScaleByDeltaTime"]
"#,
    );
    let look = input.action_maps.maps["Gameplay"].actions["Look"].action_id;
    let map = input.action_maps.maps["Gameplay"].map_id;
    let mut reader = u8_reader(&mut input, map);
    users_poll(
        &mut input,
        &[(10, "Gamepad/LeftStickX", InputValue::Axis(0.8))],
    );
    users_poll(&mut input, &[]);
    let value = u8_read(&mut input, &mut reader, look, 1).value.vector2();
    assert!((value.x - 0.2).abs() < 0.00001);
}

#[test]
fn captured_delta_provenance_survives_serialization_and_injection() {
    let mut input = u8_resource();
    let look = input.action_maps.maps["Gameplay"].actions["Look"].action_id;
    poll_button_events(
        &mut input,
        vec![make_event("Mouse/Delta", InputValue::Vector2(Vector2::new(2.0, 3.0)))],
    );
    let snapshot = crate::snapshot::capture(
        &input.primary().intent_log,
        &[look],
        &input.primary().pending_action_events,
        input.frame,
        input.time,
    );
    assert_eq!(snapshot.delta_actions, vec![look]);
    let encoded = serde_json::to_string(&snapshot).unwrap();
    let frame = serde_json::from_str(&encoded).unwrap();
    let mut replay = u8_resource();
    let map = replay.action_maps.maps["Gameplay"].map_id;
    let mut reader = u8_reader(&mut replay, map);
    replay
        .inject_frame_input(replay.primary_user(), frame)
        .unwrap();
    replay.poll_tick(0.125).unwrap();
    assert_eq!(
        u8_read(&mut replay, &mut reader, look, 1).value,
        InputValue::Vector2(Vector2::new(2.0, 3.0))
    );
    assert_eq!(
        u8_read(&mut replay, &mut reader, look, 2).value,
        InputValue::Vector2(Vector2::ZERO)
    );
}
