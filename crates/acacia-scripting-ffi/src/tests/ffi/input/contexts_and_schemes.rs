#[test]
fn push_context_no_world_returns_max() {
    let name = b"test";
    let id = unsafe {
        acacia_input_push_context(
            0,
            name.as_ptr(),
            name.len() as i32,
            0,
            name.as_ptr(),
            name.len() as i32,
            0,
            1,
        )
    };
    assert_eq!(id, u32::MAX);
}

#[test]
fn push_pop_context_round_trip() {
    let mut world = setup_world_with_input();
    enter_world(&mut world, |_| {
        let name = b"gameplay";
        let maps = b"Gameplay";
        let id = unsafe {
            acacia_input_push_context(
                0,
                name.as_ptr(),
                name.len() as i32,
                0,
                maps.as_ptr(),
                maps.len() as i32,
                0,
                1,
            )
        };
        assert_ne!(id, u32::MAX);
        assert_eq!(acacia_input_pop_context(0, id), StatusCode::Ok);
    })
    .expect("no world is bound");
}

fn push_session_context(user_index: i32, name: &[u8], session: u64) -> u32 {
    let map = b"Gameplay";
    unsafe {
        acacia_input_push_context(
            user_index,
            name.as_ptr(),
            name.len() as i32,
            0,
            map.as_ptr(),
            map.len() as i32,
            0,
            session,
        )
    }
}

#[test]
fn pop_session_contexts_pops_only_that_session() {
    let mut world = setup_world_with_input();
    enter_world(&mut world, |_| {
        let first = push_session_context(0, b"menu", 1);
        let second = push_session_context(0, b"hud", 1);
        let next = push_session_context(0, b"pause", 2);
        assert_eq!(acacia_input_pop_session_contexts(1), StatusCode::Ok);
        assert_eq!(
            acacia_input_pop_context(0, first),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_input_pop_context(0, second),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_input_pop_context(0, next), StatusCode::Ok);
    })
    .expect("no world is bound");
}

#[test]
fn pop_session_contexts_pops_that_session_for_every_user() {
    let mut world = setup_world_with_input();
    let other = world
        .resource_mut::<InputResource>()
        .add_user()
        .unwrap()
        .index()
        .unwrap() as i32;
    enter_world(&mut world, |_| {
        let primary = push_session_context(0, b"menu", 1);
        let secondary = push_session_context(other, b"menu", 1);
        let kept = push_session_context(other, b"hud", 2);
        assert_eq!(acacia_input_pop_session_contexts(1), StatusCode::Ok);
        assert_eq!(
            acacia_input_pop_context(0, primary),
            StatusCode::InvalidArgument
        );
        assert_eq!(
            acacia_input_pop_context(other, secondary),
            StatusCode::InvalidArgument
        );
        assert_eq!(acacia_input_pop_context(other, kept), StatusCode::Ok);
    })
    .expect("no world is bound");
}

#[test]
fn context_is_active_until_popped_or_its_session_ends() {
    let mut world = setup_world_with_input();
    enter_world(&mut world, |_| {
        let popped = push_session_context(0, b"menu", 1);
        let ended = push_session_context(0, b"hud", 2);
        assert_eq!(acacia_input_context_is_active(0, popped), FfiBool::TRUE);
        assert_eq!(acacia_input_context_is_active(1, popped), FfiBool::FALSE);
        assert_eq!(acacia_input_pop_context(0, popped), StatusCode::Ok);
        assert_eq!(acacia_input_context_is_active(0, popped), FfiBool::FALSE);
        assert_eq!(acacia_input_pop_session_contexts(2), StatusCode::Ok);
        assert_eq!(acacia_input_context_is_active(0, ended), FfiBool::FALSE);
    })
    .expect("no world is bound");
}

#[test]
fn pop_session_contexts_no_world_returns_error() {
    assert_eq!(
        acacia_input_pop_session_contexts(1),
        StatusCode::InternalError
    );
}

#[test]
fn pop_context_no_world_returns_error() {
    assert_eq!(acacia_input_pop_context(0, 0), StatusCode::InternalError);
}

#[test]
fn pop_context_unknown_id_returns_invalid() {
    let mut world = setup_world_with_input();
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_input_pop_context(0, 999),
            StatusCode::InvalidArgument
        );
    })
    .expect("no world is bound");
}

// --- frame ---

#[test]
fn get_frame_number_no_world_returns_zero() {
    assert_eq!(acacia_input_get_frame_number(), 0);
}

#[test]
fn get_frame_delta_no_world_returns_zero() {
    assert_eq!(acacia_input_get_frame_delta(), 0.0);
}

#[test]
fn frame_time_reports_the_last_delta_instead_of_accumulated_time() {
    let mut world = setup_world_with_input();
    world
        .resource_mut::<InputResource>()
        .poll_tick(0.25)
        .unwrap();
    world
        .resource_mut::<InputResource>()
        .poll_tick(0.125)
        .unwrap();
    enter_world(&mut world, |scope| {
        assert_eq!(acacia_input_get_frame_delta(), 0.125);
        scope.with_mut(|world| {
            world
                .resource_mut::<InputResource>()
                .poll_tick(0.0)
                .unwrap();
        });
        assert_eq!(acacia_input_get_frame_delta(), 0.0);
        scope.with_mut(|world| assert_eq!(world.resource::<InputResource>().time, 0.375));
    })
    .expect("no world is bound");
}

// --- drain events ---

#[test]
fn drain_events_null_ptr_returns_count() {
    let count = unsafe { acacia_input_drain_events(0, std::ptr::null_mut(), 0) };
    assert_eq!(count, 0);
}

#[test]
fn drain_events_negative_capacity_returns_zero() {
    let count = unsafe { acacia_input_drain_events(0, std::ptr::null_mut(), -1) };
    assert_eq!(count, 0);
}

#[test]
fn drain_events_with_payloads_copies_custom_payload() {
    let (mut world, action_id) =
        setup_world_with_typed_value_action("HandJoint", "PassThrough", Some("HandJoint"));
    let type_id = acacia_input::custom_value_type_id("HandJoint");
    {
        let input = world.resource_mut::<InputResource>();
        let schema_hash = input.action_maps.custom_value_schema_hash(type_id);
        input
            .primary_mut()
            .inject_frame_input(acacia_input::FrameInput {
                delta_actions: Vec::new(),
                actuated: Vec::new(),
                frame: 9,
                timestamp: 0.25,
                actions: vec![acacia_input::FrameActionState {
                    action_id: ActionId(action_id),
                    phase: ActionPhase::Performed,
                    value: ActionValue::custom(type_id, schema_hash, [3, 1, 4, 1]),
                }],
            });
        input
            .poll_tick(1.0 / 60.0)
            .expect("valid injected custom input should poll");
    }
    enter_world(&mut world, |_| {
        let schema_hash = acacia_input_action_value_schema_hash(0, action_id);

        let mut payload_required = MaybeUninit::new(0);
        let count = unsafe {
            acacia_input_drain_events_with_payloads(
                0,
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                0,
                Some(&mut payload_required),
            )
        };
        assert_eq!(count, 1);
        // SAFETY: the slot starts initialized and the export only stores whole values.
        assert_eq!(unsafe { payload_required.assume_init() }, 4);

        let mut event = FfiActionEvent {
            is_actuated: 0,
            action_id: 0,
            phase: FfiActionPhase::WAITING,
            value_type: 0,
            value_f0: 0.0,
            value_f1: 0.0,
            value_f2: 0.0,
            value_f3: 0.0,
            value_f4: 0.0,
            value_f5: 0.0,
            value_f6: 0.0,
            custom_type_id: 0,
            custom_schema_hash: 0,
            custom_actuated: 0,
            payload_offset: -1,
            payload_len: 0,
            timestamp: 0.0,
            frame: 0,
        };
        let mut payload = [0u8; 4];
        let count = unsafe {
            acacia_input_drain_events_with_payloads(
                0,
                &mut event,
                1,
                payload.as_mut_ptr(),
                payload.len() as i32,
                Some(&mut payload_required),
            )
        };
        assert_eq!(count, 1);
        assert_eq!(event.action_id, action_id);
        assert_eq!(event.value_type, 255);
        assert_eq!(event.custom_type_id, type_id);
        assert_eq!(event.custom_schema_hash, schema_hash);
        assert_eq!(event.custom_actuated, 1);
        assert_eq!(event.payload_offset, 0);
        assert_eq!(event.payload_len, 4);
        assert_eq!(payload, [3, 1, 4, 1]);
    })
    .expect("no world is bound");
}

fn declare_test_schemes(input: &mut InputResource, names: &[&str]) {
    input.action_maps.schemes = names
        .iter()
        .enumerate()
        .map(|(index, name)| acacia_input::mapping::ControlScheme {
            name: (*name).to_string(),
            requires: vec!["Keyboard".to_string()],
            default: index == 0,
        })
        .collect();
}

fn scheme_test_world() -> World {
    let mut world = setup_world_with_input();
    declare_test_schemes(
        world.resource_mut::<InputResource>(),
        &["KeyboardMouse", "Gamepad", "Touch"],
    );
    world
}

fn set_test_scheme(name: &str) -> StatusCode {
    unsafe { acacia_input_set_scheme(0, name.as_ptr(), name.len() as i32) }
}

fn read_scheme_batch() -> Vec<(String, String)> {
    let mut required = MaybeUninit::new(0);
    let count = unsafe {
        acacia_input_drain_scheme_changes(
            0,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            0,
            Some(&mut required),
        )
    };
    if count == 0 {
        return vec![];
    }
    let mut records = vec![
        acacia_scripting_core::FfiSchemeChange {
            previous_offset: 0,
            previous_len: 0,
            current_offset: 0,
            current_len: 0
        };
        count as usize
    ];
    // SAFETY: the slot starts initialized and the export only stores whole values.
    let utf8_len = unsafe { required.assume_init() };
    let mut utf8 = vec![0; utf8_len as usize];
    let written = unsafe {
        acacia_input_drain_scheme_changes(
            0,
            records.as_mut_ptr(),
            count,
            utf8.as_mut_ptr(),
            utf8_len,
            Some(&mut required),
        )
    };
    assert_eq!(written, count);
    records
        .iter()
        .map(|record| {
            let read = |offset: i32, len: i32| {
                String::from_utf8(utf8[offset as usize..(offset + len) as usize].to_vec()).unwrap()
            };
            (
                read(record.previous_offset, record.previous_len),
                read(record.current_offset, record.current_len),
            )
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
        world
            .resource::<InputResource>()
            .primary()
            .pending_scheme_changes
            .len(),
        1
    );
}

#[test]
fn set_scheme_null_ptr_returns_invalid() {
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
        let input = world.resource_mut::<InputResource>();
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
    let input = world.resource_mut::<InputResource>();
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
    world
        .resource_mut::<InputResource>()
        .resolve_current_raw_state(0.125);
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
fn scheme_batch_size_queries_and_short_buffers_do_not_consume_or_truncate_utf8() {
    let long = "\u{524d}".repeat(120);
    let mut world = scheme_test_world();
    declare_test_schemes(
        world.resource_mut::<InputResource>(),
        &["KeyboardMouse", &long],
    );
    let (first, second) = enter_world(&mut world, |_| {
        let first = set_test_scheme("KeyboardMouse");
        let second = set_test_scheme(&long);
        (first, second)
    })
    .expect("no world is bound");
    world
        .resource_mut::<InputResource>()
        .resolve_current_raw_state(0.125);
    let (batch, queried, repeated, too_few_bytes, too_few_records) =
        enter_world(&mut world, |_| {
            let mut required = MaybeUninit::new(0);
            let queried = unsafe {
                acacia_input_drain_scheme_changes(
                    0,
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    0,
                    Some(&mut required),
                )
            };
            let mut records = [acacia_scripting_core::FfiSchemeChange {
                previous_offset: 0,
                previous_len: 0,
                current_offset: 0,
                current_len: 0,
            }; 2];
            // SAFETY: the slot starts initialized and the export only stores whole values.
            let utf8_len = unsafe { required.assume_init() };
            let mut bytes = vec![0; utf8_len as usize];
            let too_few_records = unsafe {
                acacia_input_drain_scheme_changes(
                    0,
                    records.as_mut_ptr(),
                    1,
                    bytes.as_mut_ptr(),
                    utf8_len,
                    Some(&mut required),
                )
            };
            let too_few_bytes = unsafe {
                acacia_input_drain_scheme_changes(
                    0,
                    records.as_mut_ptr(),
                    2,
                    bytes.as_mut_ptr(),
                    utf8_len - 1,
                    Some(&mut required),
                )
            };
            let batch = read_scheme_batch();
            let repeated = read_scheme_batch();
            (batch, queried, repeated, too_few_bytes, too_few_records)
        })
        .expect("no world is bound");
    assert_eq!([first, second], [StatusCode::Ok; 2]);
    assert_eq!([queried, too_few_records, too_few_bytes], [2; 3]);
    assert_eq!(
        batch,
        [
            ("".into(), "KeyboardMouse".into()),
            ("KeyboardMouse".into(), long)
        ]
    );
    assert!(repeated.is_empty());
}

#[test]
fn push_context_rejects_invalid_blocking_without_mutating_the_stack() {
    let mut world = setup_world_with_input();
    enter_world(&mut world, |scope| {
        let name = b"Gameplay";
        let id = unsafe {
            acacia_input_push_context(
                0,
                name.as_ptr(),
                name.len() as i32,
                0,
                name.as_ptr(),
                name.len() as i32,
                255,
                1,
            )
        };
        assert_eq!(id, u32::MAX);
        scope.with_mut(|world| {
            assert!(
                world
                    .resource::<InputResource>()
                    .primary()
                    .context_stack
                    .is_empty()
            );
        });
    })
    .expect("no world is bound");
}

#[test]
fn context_capacity_error_does_not_abort_and_pop_restores_capacity() {
    let mut world = setup_world_with_input();
    enter_world(&mut world, |scope| {
        let name = b"Gameplay";
        let push = || unsafe {
            acacia_input_push_context(
                0,
                name.as_ptr(),
                name.len() as i32,
                0,
                name.as_ptr(),
                name.len() as i32,
                1,
                1,
            )
        };
        for id in 0..64 {
            assert_eq!(push(), id);
        }
        assert_eq!(push(), u32::MAX);
        scope.with_mut(|world| {
            assert_eq!(
                world
                    .resource::<InputResource>()
                    .primary()
                    .context_stack
                    .len(),
                64
            );
        });
        assert_eq!(acacia_input_pop_context(0, 0), StatusCode::Ok);
        assert_eq!(push(), 64);
    })
    .expect("no world is bound");
}

#[test]
fn drain_scheme_changes_without_input_resource_is_empty() {
    let mut world = World::new();
    enter_world(&mut world, |_| {
        let count = unsafe {
            acacia_input_drain_scheme_changes(
                0,
                std::ptr::null_mut(),
                0,
                std::ptr::null_mut(),
                0,
                None,
            )
        };
        assert_eq!(count, 0);
    })
    .expect("no world is bound");
}
