#[test]
fn find_action_null_ptr_returns_zero() {
    // SAFETY: `acacia_input_find_action` documents only `name_len` readable bytes or a zero length,
    // so a null `name_ptr` with length 5 is outside its contract; it is still never dereferenced,
    // because `checked_len` in the shared `utf8` reader returns `ArgError::Null` for a null pointer
    // with a nonzero length before any byte is read.
    let id = unsafe { acacia_input_find_action(0, std::ptr::null(), 5) };
    assert_eq!(id, 0);
}

#[test]
fn find_action_negative_len_returns_zero() {
    let name = b"Jump";
    // SAFETY: `name` borrows a live static literal, but length -1 is outside the export's contract
    // (`name_len` readable bytes or 0); `Len::to_usize` in the shared `utf8` reader rejects it as
    // `ArgError::NegativeLength` before the pointer is used.
    let id = unsafe { acacia_input_find_action(0, name.as_ptr(), -1) };
    assert_eq!(id, 0);
}

#[test]
fn find_action_invalid_utf8_returns_zero() {
    let bad = [0xFF, 0xFE];
    // SAFETY: `bad` is a live two-byte array on this frame and `bad.len()` is passed as `name_len`,
    // so the export reads only those two bytes before rejecting them as invalid UTF-8.
    let id = unsafe { acacia_input_find_action(0, bad.as_ptr(), bad.len() as i32) };
    assert_eq!(id, 0);
}

#[test]
fn find_action_no_world_returns_zero() {
    let name = b"Test/Jump";
    // SAFETY: `name` borrows the static 9-byte literal `Test/Jump` and `name.len()` is passed as
    // `name_len`, so every byte the export reads is in bounds; with no world bound it returns 0
    // after the read.
    let id = unsafe { acacia_input_find_action(0, name.as_ptr(), name.len() as i32) };
    assert_eq!(id, 0);
}

#[test]
fn find_action_with_world_finds_interned_action() {
    let (mut world, expected_id) = setup_world_with_action("Jump");
    enter_world(&mut world, |_| {
        let name = b"Test/Jump";
        // SAFETY: `name` borrows the static literal `Test/Jump`, which outlives the call, and its
        // exact length is passed as `name_len`, so the lookup reads only those 9 bytes.
        let id = unsafe { acacia_input_find_action(0, name.as_ptr(), name.len() as i32) };
        assert_eq!(id, expected_id);
    })
    .expect("no world is bound");
}

#[test]
fn find_action_unknown_name_returns_zero() {
    let mut world = setup_world_with_input();
    enter_world(&mut world, |_| {
        let name = b"Unknown/Action";
        // SAFETY: `name` borrows the static literal `Unknown/Action` and its exact byte length is
        // passed, so the export reads only bytes inside that literal.
        let id = unsafe { acacia_input_find_action(0, name.as_ptr(), name.len() as i32) };
        assert_eq!(id, 0);
    })
    .expect("no world is bound");
}

#[test]
fn action_value_kind_no_world_returns_none() {
    assert_eq!(acacia_input_action_value_kind(0, 1), 0);
}

#[test]
fn action_value_kind_reports_declared_type() {
    let (mut world, jump_id) = setup_world_with_typed_action("Jump", "Button");
    enter_world(&mut world, |_| {
        assert_eq!(acacia_input_action_value_kind(0, jump_id), 1);
    })
    .expect("no world is bound");

    let (mut world, aim_id) = setup_world_with_typed_action("Aim", "Axis");
    enter_world(&mut world, |_| {
        assert_eq!(acacia_input_action_value_kind(0, aim_id), 2);
    })
    .expect("no world is bound");

    let (mut world, move_id) = setup_world_with_typed_action("Move", "Vector2");
    enter_world(&mut world, |_| {
        assert_eq!(acacia_input_action_value_kind(0, move_id), 3);
    })
    .expect("no world is bound");

    let (mut world, pose_id) =
        setup_world_with_typed_value_action("HandPose", "PassThrough", Some("Pose"));
    enter_world(&mut world, |_| {
        assert_eq!(acacia_input_action_value_kind(0, pose_id), 6);
    })
    .expect("no world is bound");

    let (mut world, custom_id) =
        setup_world_with_typed_value_action("HandJoint", "PassThrough", Some("HandJoint"));
    enter_world(&mut world, |_| {
        assert_eq!(acacia_input_action_value_kind(0, custom_id), 255);
    })
    .expect("no world is bound");
}

#[test]
fn action_value_type_id_reports_custom_hash() {
    let (mut world, custom_id) =
        setup_world_with_typed_value_action("HandJoint", "PassThrough", Some("HandJoint"));
    enter_world(&mut world, |_| {
        assert_eq!(
            acacia_input_action_value_type_id(0, custom_id),
            acacia_input::custom_value_type_id("HandJoint")
        );
    })
    .expect("no world is bound");
}

// --- is_pressed / was_pressed / was_released ---

#[test]
fn is_pressed_no_world_returns_false() {
    assert_eq!(acacia_input_is_pressed(0, 1), FfiBool::FALSE);
}

#[test]
fn is_pressed_with_world_no_intents_returns_false() {
    let mut world = setup_world_with_input();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_input_is_pressed(0, 1), FfiBool::FALSE);
    })
    .expect("no world is bound");
}

#[test]
fn is_pressed_with_intent() {
    let (mut world, action_id) = setup_world_with_action("Jump");
    {
        let input = world.resource_mut::<InputResource>();
        input
            .primary_mut()
            .intent_log
            .push(acacia_input::ActionIntent {
                action_id: ActionId(action_id),
                phase: ActionPhase::Started,
                value: ActionValue::Bool(true),
                timestamp: 0.1,
                frame: 1,
                ..Default::default()
            });
    }
    enter_world(&mut world, |_| {
        assert_eq!(acacia_input_is_pressed(0, action_id), FfiBool::TRUE);
    })
    .expect("no world is bound");
}

#[test]
fn was_pressed_no_world_returns_false() {
    assert_eq!(acacia_input_was_pressed(0, 1), FfiBool::FALSE);
}

#[test]
fn was_released_no_world_returns_false() {
    assert_eq!(acacia_input_was_released(0, 1), FfiBool::FALSE);
}

// --- get_value ---

#[test]
fn get_value_null_returns_invalid_argument() {
    let status = acacia_input_get_value(0, 1, None);
    assert_eq!(status, StatusCode::InvalidArgument);
    assert_eq!(
        acacia_scripting_core::error_buffer::peek_last_error(),
        "out_value: null pointer"
    );
}

#[test]
fn get_value_no_world_writes_zero() {
    let mut value = MaybeUninit::new(999.0f32);
    let status = acacia_input_get_value(0, 1, Some(&mut value));
    assert_eq!(status, StatusCode::InternalError);
    // SAFETY: the slot starts initialized and the export only stores whole values.
    assert_eq!(unsafe { value.assume_init() }, 0.0);
}

#[test]
fn get_value_with_axis_intent() {
    let (mut world, action_id) = setup_world_with_action("Aim");
    {
        let input = world.resource_mut::<InputResource>();
        input
            .primary_mut()
            .intent_log
            .push(acacia_input::ActionIntent {
                action_id: ActionId(action_id),
                phase: ActionPhase::Performed,
                value: ActionValue::Axis(0.75),
                timestamp: 0.1,
                frame: 1,
                ..Default::default()
            });
    }
    enter_world(&mut world, |_| {
        let mut value = MaybeUninit::<f32>::uninit();
        let status = acacia_input_get_value(0, action_id, Some(&mut value));
        assert_eq!(status, StatusCode::Ok);
        // SAFETY: the export returned Ok, so it wrote the slot.
        let value = unsafe { value.assume_init() };
        assert!((value - 0.75).abs() < 1e-6);
    })
    .expect("no world is bound");
}

// --- get_value_bool ---

#[test]
fn get_value_bool_no_world_returns_false() {
    let result = acacia_input_get_value_bool(0, 1);
    assert_eq!(result, FfiBool::FALSE);
}

// --- get_value_vec2 ---

#[test]
fn get_value_vec2_null_returns_invalid_argument() {
    let status = acacia_input_get_value_vec2(0, 1, None);
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn get_value_vec2_no_world_writes_zero() {
    let mut v = MaybeUninit::new(FfiVec2 { x: 99.0, y: 99.0 });
    let status = acacia_input_get_value_vec2(0, 1, Some(&mut v));
    assert_eq!(status, StatusCode::InternalError);
    // SAFETY: the slot starts initialized and the export only stores whole values.
    let v = unsafe { v.assume_init() };
    assert_eq!(v.x, 0.0);
    assert_eq!(v.y, 0.0);
}

#[test]
fn get_value_tagged_null_returns_invalid_argument() {
    let status = acacia_input_get_value_tagged(0, 1, None);
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn get_value_tagged_no_world_writes_none() {
    let mut value = MaybeUninit::new(FfiControlValue {
        value_type: 99,
        value_f0: 1.0,
        value_f1: 1.0,
        value_f2: 1.0,
        value_f3: 1.0,
        value_f4: 1.0,
        value_f5: 1.0,
        value_f6: 1.0,
        custom_type_id: 99,
        custom_schema_hash: 99,
        custom_actuated: 99,
        payload_len: 99,
    });
    let status = acacia_input_get_value_tagged(0, 1, Some(&mut value));
    assert_eq!(status, StatusCode::InternalError);
    // SAFETY: the slot starts initialized and the export only stores whole values.
    let value = unsafe { value.assume_init() };
    assert_eq!(value.value_type, 0);
    assert_eq!(value.payload_len, 0);
}

#[test]
fn get_value_tagged_reads_pose_value() {
    let (mut world, action_id) =
        setup_world_with_typed_value_action("HandPose", "PassThrough", Some("Pose"));
    {
        let input = world.resource_mut::<InputResource>();
        input
            .primary_mut()
            .intent_log
            .push(acacia_input::ActionIntent {
                action_id: ActionId(action_id),
                phase: ActionPhase::Performed,
                value: ActionValue::Pose {
                    position: [1.0, 2.0, 3.0],
                    rotation: [0.0, 0.5, 0.0, 0.8660254],
                },
                timestamp: 0.1,
                frame: 1,
                ..Default::default()
            });
    }
    enter_world(&mut world, |_| {
        let mut value = MaybeUninit::uninit();
        let status = acacia_input_get_value_tagged(0, action_id, Some(&mut value));
        assert_eq!(status, StatusCode::Ok);
        // SAFETY: the export returned Ok, so it wrote the slot.
        let value: FfiControlValue = unsafe { value.assume_init() };
        assert_eq!(value.value_type, 6);
        assert_eq!(value.value_f0, 1.0);
        assert_eq!(value.value_f1, 2.0);
        assert_eq!(value.value_f2, 3.0);
        assert_eq!(value.value_f3, 0.0);
        assert_eq!(value.value_f4, 0.5);
        assert_eq!(value.value_f5, 0.0);
        assert_eq!(value.value_f6, 0.8660254);
    })
    .expect("no world is bound");
}

#[test]
fn get_value_custom_reads_matching_payload() {
    let (mut world, action_id) =
        setup_world_with_typed_value_action("HandJoint", "PassThrough", Some("HandJoint"));
    let type_id = acacia_input::custom_value_type_id("HandJoint");
    {
        let input = world.resource_mut::<InputResource>();
        let schema_hash = input.action_maps.custom_value_schema_hash(type_id);
        input
            .primary_mut()
            .intent_log
            .push(acacia_input::ActionIntent {
                action_id: ActionId(action_id),
                phase: ActionPhase::Performed,
                value: ActionValue::custom(type_id, schema_hash, [1, 2, 3, 4]),
                timestamp: 0.1,
                frame: 1,
                ..Default::default()
            });
    }
    enter_world(&mut world, |_| {
        let mut required = MaybeUninit::new(-1);
        // SAFETY: A null `out_ptr` is one of the two cases `acacia_input_get_value_custom`
        // documents, so with capacity 0 this is a size query that writes no payload bytes;
        // `required` is a local `MaybeUninit<i32>` borrowed exclusively for the out slot.
        let status = unsafe {
            acacia_input_get_value_custom(
                0,
                action_id,
                type_id,
                acacia_input_action_value_schema_hash(0, action_id),
                std::ptr::null_mut(),
                0,
                Some(&mut required),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        // SAFETY: the slot starts initialized and the export only stores whole values.
        assert_eq!(unsafe { required.assume_init() }, 4);

        let mut payload = [0u8; 4];
        // SAFETY: `payload` is a live, unaliased 4-byte array on this frame and `payload.len()` is
        // passed as `out_capacity`, so the export copies at most those 4 bytes.
        let status = unsafe {
            acacia_input_get_value_custom(
                0,
                action_id,
                type_id,
                acacia_input_action_value_schema_hash(0, action_id),
                payload.as_mut_ptr(),
                payload.len() as i32,
                Some(&mut required),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        // SAFETY: the slot starts initialized and the export only stores whole values.
        assert_eq!(unsafe { required.assume_init() }, 4);
        assert_eq!(payload, [1, 2, 3, 4]);
    })
    .expect("no world is bound");
}

#[test]
fn get_value_custom_distinguishes_empty_payload_from_missing_value() {
    let (mut world, action_id) = setup_world_with_zero_byte_custom_value_action("Marker", "Marker");
    let type_id = acacia_input::custom_value_type_id("Marker");
    let schema_hash = world
        .resource::<InputResource>()
        .action_maps
        .custom_value_schema_hash(type_id);
    enter_world(&mut world, |_| {
        let mut required = MaybeUninit::new(-1);
        // SAFETY: `out_ptr` is null, which the export's contract allows, so this size query writes
        // no payload; only the local `required` slot is written, through its exclusive borrow.
        let status = unsafe {
            acacia_input_get_value_custom(
                0,
                action_id,
                type_id,
                schema_hash,
                std::ptr::null_mut(),
                0,
                Some(&mut required),
            )
        };
        assert_eq!(status, StatusCode::ComponentNotFound);
        // SAFETY: the slot starts initialized and the export only stores whole values.
        assert_eq!(unsafe { required.assume_init() }, 0);
    })
    .expect("no world is bound");
    {
        let input = world.resource_mut::<InputResource>();
        input
            .primary_mut()
            .intent_log
            .push(acacia_input::ActionIntent {
                action_id: ActionId(action_id),
                phase: ActionPhase::Performed,
                value: ActionValue::custom(type_id, schema_hash, []),
                timestamp: 0.1,
                frame: 1,
                ..Default::default()
            });
    }
    enter_world(&mut world, |_| {
        let mut required = MaybeUninit::new(-1);
        // SAFETY: Null `out_ptr` with capacity 0 is the documented size query, so after the empty
        // payload was pushed the export still writes no payload bytes, only `required`.
        let status = unsafe {
            acacia_input_get_value_custom(
                0,
                action_id,
                type_id,
                schema_hash,
                std::ptr::null_mut(),
                0,
                Some(&mut required),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        // SAFETY: the slot starts initialized and the export only stores whole values.
        assert_eq!(unsafe { required.assume_init() }, 0);
    })
    .expect("no world is bound");
}

// --- get_phase ---

#[test]
fn get_phase_no_world_returns_waiting() {
    assert_eq!(acacia_input_get_phase(0, 1), FfiActionPhase::WAITING);
}

// --- was_performed_within / was_released_within ---

#[test]
fn was_performed_within_no_world_returns_false() {
    assert_eq!(acacia_input_was_performed_within(0, 1, 1.0), FfiBool::FALSE);
}

#[test]
fn was_released_within_no_world_returns_false() {
    assert_eq!(acacia_input_was_released_within(0, 1, 1.0), FfiBool::FALSE);
}

// --- phase_duration ---

#[test]
fn phase_duration_no_world_returns_zero() {
    assert_eq!(acacia_input_phase_duration(0, 1), 0.0);
}

// --- press_count ---

#[test]
fn press_count_no_world_returns_zero() {
    assert_eq!(acacia_input_press_count(0, 1, 1.0), 0);
}

// --- read_history ---

#[test]
fn read_history_null_ptr_returns_count() {
    // SAFETY: `out_ptr` is null, which `acacia_input_read_history` allows, so the export only
    // counts the history and writes no entries.
    let count = unsafe { acacia_input_read_history(0, 1, 1.0, std::ptr::null_mut(), 0) };
    assert_eq!(count, 0);
}

#[test]
fn read_history_negative_capacity_returns_zero() {
    // SAFETY: `out_ptr` is null, which the contract allows for any capacity, and `query_out_slice`
    // rejects capacity -1 as a negative length before it looks at the pointer, so nothing is
    // written.
    let count = unsafe { acacia_input_read_history(0, 1, 1.0, std::ptr::null_mut(), -1) };
    assert_eq!(count, 0);
}

#[test]
fn read_history_with_payloads_copies_custom_payload() {
    let (mut world, action_id) =
        setup_world_with_typed_value_action("HandJoint", "PassThrough", Some("HandJoint"));
    let type_id = acacia_input::custom_value_type_id("HandJoint");
    {
        let input = world.resource_mut::<InputResource>();
        let schema_hash = input.action_maps.custom_value_schema_hash(type_id);
        input.time = 0.1;
        input
            .primary_mut()
            .intent_log
            .push(acacia_input::ActionIntent {
                action_id: ActionId(action_id),
                phase: ActionPhase::Performed,
                value: ActionValue::custom(type_id, schema_hash, [9, 8, 7, 6]),
                timestamp: 0.1,
                frame: 1,
                device: Some(DeviceId(u32::MAX)),
                ..Default::default()
            });
    }
    enter_world(&mut world, |_| {
        let schema_hash = acacia_input_action_value_schema_hash(0, action_id);

        let mut payload_required = MaybeUninit::new(0);
        // SAFETY: Both `out_ptr` and `payload_ptr` are null, the size query the contract allows, so
        // no entry or payload byte is written; `payload_required` is an exclusive borrow of a local
        // slot.
        let count = unsafe {
            acacia_input_read_history_with_payloads(
                0,
                action_id,
                1.0,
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

        let mut entry = FfiIntentEntry {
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
            sequence: 0,
            device_id: 0,
            has_device: 0,
        };
        let mut payload = [0u8; 4];
        // SAFETY: `&mut entry` is one initialized, aligned `FfiIntentEntry` on this frame passed
        // with capacity 1, and `payload` is a live 4-byte array passed with its own length, so
        // every write lands in these unaliased locals.
        let count = unsafe {
            acacia_input_read_history_with_payloads(
                0,
                action_id,
                1.0,
                &mut entry,
                1,
                payload.as_mut_ptr(),
                payload.len() as i32,
                Some(&mut payload_required),
            )
        };
        assert_eq!(count, 1);
        assert_eq!(entry.value_type, 255);
        assert_eq!(entry.custom_type_id, type_id);
        assert_eq!(entry.custom_schema_hash, schema_hash);
        assert_eq!(entry.custom_actuated, 1);
        assert_eq!(entry.payload_offset, 0);
        assert_eq!(entry.payload_len, 4);
        assert_eq!(payload, [9, 8, 7, 6]);

        // SAFETY: As in the history read above, `&mut entry` is one writable entry for capacity 1
        // and `payload` is the same 4-byte array passed with capacity 4; neither is borrowed
        // elsewhere during the call.
        let count = unsafe {
            acacia_input_read_trace_with_payloads(
                0,
                0,
                &mut entry,
                1,
                payload.as_mut_ptr(),
                4,
                Some(&mut payload_required),
            )
        };
        assert_eq!(count, 1);
        assert_eq!(entry.sequence, 1);
        assert_eq!(entry.has_device, 1);
        assert_eq!(entry.device_id, u32::MAX);
        assert_eq!(payload, [9, 8, 7, 6]);
        assert_eq!(
            // SAFETY: Both buffers are null with capacity 0, the size query
            // `acacia_input_read_trace_with_payloads` allows, so reading past `entry.sequence`
            // writes only the local `payload_required` slot.
            unsafe {
                acacia_input_read_trace_with_payloads(
                    0,
                    entry.sequence,
                    std::ptr::null_mut(),
                    0,
                    std::ptr::null_mut(),
                    0,
                    Some(&mut payload_required),
                )
            },
            0
        );
        // SAFETY: the slot starts initialized and the export only stores whole values.
        assert_eq!(unsafe { payload_required.assume_init() }, 0);
    })
    .expect("no world is bound");
}

// --- consume ---
