#[test]
fn push_context_null_name_returns_max() {
    let id = unsafe { acacia_input_push_context(std::ptr::null(), 0, 0, std::ptr::null(), 0, 0) };
    assert_eq!(id, u32::MAX);
}

#[test]
fn push_context_no_world_returns_max() {
    clear_world_ptr();
    let name = b"test";
    let id = unsafe {
        acacia_input_push_context(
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
    set_world_ptr(&mut world as *mut World);
    let name = b"gameplay";
    let maps = b"Gameplay";
    let id = unsafe {
        acacia_input_push_context(
            name.as_ptr(),
            name.len() as i32,
            0,
            maps.as_ptr(),
            maps.len() as i32,
            0,
        )
    };
    assert_ne!(id, u32::MAX);
    assert_eq!(acacia_input_pop_context(id), StatusCode::Ok);
    clear_world_ptr();
}

fn push_session_context(name: &[u8], session: u64) -> u32 {
    let maps = b"Gameplay";
    unsafe {
        acacia_input_push_context(
            name.as_ptr(),
            name.len() as i32,
            0,
            maps.as_ptr(),
            maps.len() as i32,
            0,
            0,
            session,
        )
    }
}

#[test]
fn pop_session_contexts_pops_only_that_session() {
    let mut world = setup_world_with_input();
    set_world_ptr(&mut world as *mut World);
    let first = push_session_context(b"menu", 1);
    let second = push_session_context(b"hud", 1);
    let next = push_session_context(b"pause", 2);
    assert_eq!(acacia_input_pop_session_contexts(1), StatusCode::Ok);
    assert_eq!(acacia_input_pop_context(first), StatusCode::InvalidArgument);
    assert_eq!(acacia_input_pop_context(second), StatusCode::InvalidArgument);
    assert_eq!(acacia_input_pop_context(next), StatusCode::Ok);
    clear_world_ptr();
}

#[test]
fn pop_session_contexts_no_world_returns_error() {
    clear_world_ptr();
    assert_eq!(acacia_input_pop_session_contexts(1), StatusCode::InternalError);
}

#[test]
fn pop_context_no_world_returns_error() {
    clear_world_ptr();
    assert_eq!(acacia_input_pop_context(0), StatusCode::InternalError);
}

#[test]
fn pop_context_unknown_id_returns_invalid() {
    let mut world = setup_world_with_input();
    set_world_ptr(&mut world as *mut World);
    assert_eq!(acacia_input_pop_context(999), StatusCode::InvalidArgument);
    clear_world_ptr();
}

// --- frame ---

#[test]
fn get_frame_number_no_world_returns_zero() {
    clear_world_ptr();
    assert_eq!(acacia_input_get_frame_number(), 0);
}

#[test]
fn get_frame_delta_no_world_returns_zero() {
    clear_world_ptr();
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
    set_world_ptr(&mut world as *mut World);
    assert_eq!(acacia_input_get_frame_delta(), 0.125);
    world
        .resource_mut::<InputResource>()
        .poll_tick(0.0)
        .unwrap();
    assert_eq!(acacia_input_get_frame_delta(), 0.0);
    assert_eq!(world.resource::<InputResource>().time, 0.375);
    clear_world_ptr();
}

// --- drain events ---

#[test]
fn drain_events_null_ptr_returns_count() {
    clear_world_ptr();
    let count = unsafe { acacia_input_drain_events(std::ptr::null_mut(), 0) };
    assert_eq!(count, 0);
}

#[test]
fn drain_events_negative_capacity_returns_zero() {
    let count = unsafe { acacia_input_drain_events(std::ptr::null_mut(), -1) };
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
        input.inject_frame_input(acacia_input::FrameInput {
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
    set_world_ptr(&mut world as *mut World);
    let schema_hash = acacia_input_action_value_schema_hash(action_id as u64 + 1);

    let mut payload_required = 0;
    let count = unsafe {
        acacia_input_drain_events_with_payloads(
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            0,
            &mut payload_required,
        )
    };
    assert_eq!(count, 1);
    assert_eq!(payload_required, 4);

    let mut event = FfiActionEvent {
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
            &mut event,
            1,
            payload.as_mut_ptr(),
            payload.len() as i32,
            &mut payload_required,
        )
    };
    assert_eq!(count, 1);
    assert_eq!(event.action_id, action_id as u64 + 1);
    assert_eq!(event.value_type, 255);
    assert_eq!(event.custom_type_id, type_id);
    assert_eq!(event.custom_schema_hash, schema_hash);
    assert_eq!(event.custom_actuated, 1);
    assert_eq!(event.payload_offset, 0);
    assert_eq!(event.payload_len, 4);
    assert_eq!(payload, [3, 1, 4, 1]);

    clear_world_ptr();
}

// --- set scheme ---

#[test]
fn set_scheme_changes_active_scheme() {
    let mut world = setup_world_with_input();
    set_world_ptr(&mut world as *mut World);
    let scheme = b"gamepad";
    let status = unsafe { acacia_input_set_scheme(scheme.as_ptr(), scheme.len() as i32) };
    assert_eq!(status, StatusCode::Ok);
    let mut buf = [0u8; 64];
    let len = unsafe { acacia_input_active_scheme(buf.as_mut_ptr(), 64) };
    assert_eq!(&buf[..len as usize], b"gamepad");
    clear_world_ptr();
}

#[test]
fn set_scheme_same_value_is_noop() {
    let mut world = setup_world_with_input();
    set_world_ptr(&mut world as *mut World);
    let scheme = b"gamepad";
    unsafe { acacia_input_set_scheme(scheme.as_ptr(), scheme.len() as i32) };
    // Clear the event from the first set
    let input = world.resource_mut::<InputResource>();
    input.pending_scheme_changes.clear();
    set_world_ptr(&mut world as *mut World);
    // Set again with same value
    unsafe { acacia_input_set_scheme(scheme.as_ptr(), scheme.len() as i32) };
    let input = world.resource::<InputResource>();
    assert!(input.pending_scheme_changes.is_empty());
    clear_world_ptr();
}

#[test]
fn set_scheme_null_ptr_returns_invalid() {
    let status = unsafe { acacia_input_set_scheme(std::ptr::null(), 5) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn set_scheme_no_world_returns_error() {
    clear_world_ptr();
    let scheme = b"gamepad";
    let status = unsafe { acacia_input_set_scheme(scheme.as_ptr(), scheme.len() as i32) };
    assert_eq!(status, StatusCode::InternalError);
}

// --- drain scheme changes ---

#[test]
fn drain_scheme_changes_returns_zero_when_none() {
    let mut world = setup_world_with_input();
    set_world_ptr(&mut world as *mut World);
    let count = unsafe { acacia_input_drain_scheme_changes(std::ptr::null_mut(), 0) };
    assert_eq!(count, 0);
    clear_world_ptr();
}

#[test]
fn drain_scheme_changes_returns_len_and_copies_name() {
    let mut world = setup_world_with_input();
    set_world_ptr(&mut world as *mut World);
    let scheme = b"keyboard_mouse";
    unsafe { acacia_input_set_scheme(scheme.as_ptr(), scheme.len() as i32) };
    let mut buf = [0u8; 64];
    let len = unsafe { acacia_input_drain_scheme_changes(buf.as_mut_ptr(), 64) };
    assert_eq!(len, 18);
    assert_eq!(&buf[..4], &14u32.to_le_bytes());
    assert_eq!(&buf[4..18], b"keyboard_mouse");
    let again = unsafe { acacia_input_drain_scheme_changes(buf.as_mut_ptr(), 64) };
    assert_eq!(again, 0, "a full drain clears the pending changes");
    clear_world_ptr();
}

#[test]
fn drain_scheme_changes_returns_every_change_in_order() {
    let mut world = setup_world_with_input();
    set_world_ptr(&mut world as *mut World);
    for scheme in [&b"gamepad"[..], &b"touch"[..]] {
        unsafe { acacia_input_set_scheme(scheme.as_ptr(), scheme.len() as i32) };
    }
    let mut buf = [0u8; 64];
    let len = unsafe { acacia_input_drain_scheme_changes(buf.as_mut_ptr(), 64) };
    assert_eq!(len, 20);
    assert_eq!(&buf[..4], &7u32.to_le_bytes());
    assert_eq!(&buf[4..11], b"gamepad");
    assert_eq!(&buf[11..15], &5u32.to_le_bytes());
    assert_eq!(&buf[15..20], b"touch");
    clear_world_ptr();
}

#[test]
fn drain_scheme_changes_null_buffer_returns_len() {
    let mut world = setup_world_with_input();
    set_world_ptr(&mut world as *mut World);
    let scheme = b"touch";
    unsafe { acacia_input_set_scheme(scheme.as_ptr(), scheme.len() as i32) };
    let len = unsafe { acacia_input_drain_scheme_changes(std::ptr::null_mut(), 0) };
    assert_eq!(len, 9);
    let mut small = [0u8; 4];
    let len = unsafe { acacia_input_drain_scheme_changes(small.as_mut_ptr(), 4) };
    assert_eq!(len, 9, "a buffer too small leaves the changes pending");
    let mut buf = [0u8; 9];
    let len = unsafe { acacia_input_drain_scheme_changes(buf.as_mut_ptr(), 9) };
    assert_eq!(len, 9);
    assert_eq!(&buf[4..], b"touch");
    clear_world_ptr();
}

#[test]
fn drain_scheme_changes_without_input_resource_is_empty() {
    let mut world = World::new();
    set_world_ptr(&mut world as *mut World);
    let count = unsafe { acacia_input_drain_scheme_changes(std::ptr::null_mut(), 0) };
    assert_eq!(count, 0);
    clear_world_ptr();
}

#[test]
fn push_context_rejects_invalid_blocking_without_mutating_the_stack() {
    let mut world = setup_world_with_input();
    set_world_ptr(&mut world as *mut World);
    let name = b"Gameplay";
    let id = unsafe {
        acacia_input_push_context(
            name.as_ptr(),
            name.len() as i32,
            0,
            name.as_ptr(),
            name.len() as i32,
            255,
        )
    };
    assert_eq!(id, u32::MAX);
    assert!(world.resource::<InputResource>().context_stack.is_empty());
    clear_world_ptr();
}

#[test]
fn context_capacity_error_does_not_abort_and_pop_restores_capacity() {
    let mut world = setup_world_with_input();
    set_world_ptr(&mut world as *mut World);
    let name = b"Gameplay";
    let push = || unsafe {
        acacia_input_push_context(
            name.as_ptr(),
            name.len() as i32,
            0,
            name.as_ptr(),
            name.len() as i32,
            1,
        )
    };
    for id in 0..64 {
        assert_eq!(push(), id);
    }
    assert_eq!(push(), u32::MAX);
    assert_eq!(world.resource::<InputResource>().context_stack.len(), 64);
    assert_eq!(acacia_input_pop_context(0), StatusCode::Ok);
    assert_eq!(push(), 64);
    clear_world_ptr();
}
