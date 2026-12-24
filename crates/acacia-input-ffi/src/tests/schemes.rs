fn declare_test_schemes(input: &mut InputState, names: &[&str]) {
    input.action_maps.schemes = names
        .iter()
        .enumerate()
        .map(|(index, name)| {
            acacia_input::engine::control_scheme_new((*name).to_string(), vec!["Keyboard".to_string()], index == 0)
        })
        .collect();
}

fn scheme_test_world() -> World {
    let mut world = setup_world_with_input();
    declare_test_schemes(
        InputState::of_mut(&mut world.resource_mut::<Input>()),
        &["KeyboardMouse", "Gamepad", "Touch"],
    );
    world
}

fn set_test_scheme(name: &str) -> StatusCode {
    // SAFETY: `name` is a borrowed `&str` passed with its byte length, so `acacia_input_set_scheme`
    // reads only bytes the borrow keeps alive for the call.
    unsafe { acacia_input_set_scheme(0, name.as_ptr(), name.len() as i32) }
}

fn read_scheme_batch() -> Vec<(String, String)> {
    let (events, arena) = drain_input_engine_events();
    events
        .into_iter()
        .filter(|e| e.event_id == acacia_events::EventId::INPUT_SCHEME_CHANGED.0)
        .map(|e| {
            let slice = &arena[e.payload_offset as usize..(e.payload_offset + e.payload_len) as usize];
            let mut reader = acacia_events::ArenaReader::new(slice);
            let prev = reader.read_str().unwrap().to_owned();
            let curr = reader.read_str().unwrap().to_owned();
            (prev, curr)
        })
        .collect()
}

#[test]
fn set_scheme_changes_active_scheme() {
    let mut world = scheme_test_world();
    let (bytes, status, length) = enter_world(&mut world, |_| {
        let status = set_test_scheme("Gamepad");
        let mut bytes = [0; 64];
        let length =
            // SAFETY: `bytes` is a live 64-byte array on this frame and `bytes.len()` is the
            // capacity passed, so the scheme name copy stays inside it.
            unsafe { acacia_input_active_scheme(0, bytes.as_mut_ptr(), bytes.len() as i32) };
        (bytes, status, length)
    })
    .expect("no world is bound");
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(&bytes[..length as usize], b"Gamepad");
}

#[test]
fn set_scheme_same_value_is_noop() {
    let mut world = scheme_test_world();
    let (first, second) = enter_world(&mut world, |_| {
        let first = set_test_scheme("Gamepad");
        let second = set_test_scheme("Gamepad");
        (first, second)
    })
    .expect("no world is bound");
    assert_eq!(first, StatusCode::Ok);
    assert_eq!(second, StatusCode::Ok);
    assert_eq!(
        InputState::of(&world.resource::<Input>())
            .primary()
            .pending_scheme_changes
            .len(),
        1
    );
}

#[test]
fn set_scheme_null_ptr_returns_invalid() {
    // SAFETY: A null `scheme_ptr` with length 5 is outside `acacia_input_set_scheme`'s contract
    // (readable bytes or a zero length), but `checked_len` in the shared `utf8` reader returns
    // `ArgError::Null` before any byte is read.
    let status = unsafe { acacia_input_set_scheme(0, std::ptr::null(), 5) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn set_scheme_no_world_returns_error() {
    assert_eq!(set_test_scheme("Gamepad"), StatusCode::InternalError);
}

#[test]
fn undeclared_scheme_name_is_rejected_and_bindings_stay_active() {
    let (mut world, id) = setup_world_with_action("Jump");
    {
        let mut input = world.resource_mut::<Input>();
let input = InputState::of_mut(&mut input);
        input
            .primary_mut()
            .context_stack
            .push(acacia_input::InputContextDescriptor {
                name: "Test".into(),
                priority: 0,
                map: "Test".into(),
                blocking: acacia_input::InputBlocking::None,
            })
            .unwrap();
        input.drive_keyboard_held(&["Space"]);
        input.resolve_current_raw_state(0.125);
    }
    let status =
        enter_world(&mut world, |_| set_test_scheme("Undeclared")).expect("no world is bound");
    let mut input = world.resource_mut::<Input>();
    let input = InputState::of_mut(&mut input);
    input.resolve_current_raw_state(0.125);
    assert_eq!(status, StatusCode::InvalidArgument);
    assert!(input.primary().active_scheme.is_none());
    assert!(input.primary().pending_scheme_changes.is_empty());
    assert!(
        input
            .primary()
            .intent_log
            .is_pressed(acacia_input::ActionId(id))
    );
}

#[test]
fn scheme_changes_wait_until_the_next_frame_and_drain_once_in_order() {
    let mut world = scheme_test_world();
    let (first, same_frame, second, third) = enter_world(&mut world, |_| {
        let first = set_test_scheme("KeyboardMouse");
        let second = set_test_scheme("Gamepad");
        let third = set_test_scheme("Touch");
        let same_frame = read_scheme_batch();
        (first, same_frame, second, third)
    })
    .expect("no world is bound");
    InputState::of_mut(&mut world.resource_mut::<Input>())
        .resolve_current_raw_state(0.125);
    crate::common::publish_world_input_events(&mut world);
    let (next_frame, repeated) = enter_world(&mut world, |_| {
        let next_frame = read_scheme_batch();
        let repeated = read_scheme_batch();
        (next_frame, repeated)
    })
    .expect("no world is bound");
    assert_eq!([first, second, third], [StatusCode::Ok; 3]);
    assert!(same_frame.is_empty());
    assert_eq!(
        next_frame,
        [
            ("".into(), "KeyboardMouse".into()),
            ("KeyboardMouse".into(), "Gamepad".into()),
            ("Gamepad".into(), "Touch".into())
        ]
    );
    assert!(repeated.is_empty());
}

#[test]
fn scheme_batch_preserves_long_utf8_names() {
    let long = "\u{524d}".repeat(120);
    let mut world = scheme_test_world();
    declare_test_schemes(
        InputState::of_mut(&mut world.resource_mut::<Input>()),
        &["KeyboardMouse", &long],
    );
    let (first, second) = enter_world(&mut world, |_| {
        let first = set_test_scheme("KeyboardMouse");
        let second = set_test_scheme(&long);
        (first, second)
    })
    .expect("no world is bound");
    InputState::of_mut(&mut world.resource_mut::<Input>())
        .resolve_current_raw_state(0.125);
    crate::common::publish_world_input_events(&mut world);
    let (batch, repeated) = enter_world(&mut world, |_| {
        let batch = read_scheme_batch();
        let repeated = read_scheme_batch();
        (batch, repeated)
    })
    .expect("no world is bound");
    assert_eq!([first, second], [StatusCode::Ok; 2]);
    assert_eq!(
        batch,
        [
            ("".into(), "KeyboardMouse".into()),
            ("KeyboardMouse".into(), long)
        ]
    );
    assert!(repeated.is_empty());
}
