#[test]
fn find_action_null_ptr_returns_zero() {
    let id = unsafe { acacia_input_find_action(0, std::ptr::null(), 5) };
    assert_eq!(id, 0);
}

#[test]
fn find_action_negative_len_returns_zero() {
    let name = b"Jump";
    let id = unsafe { acacia_input_find_action(0, name.as_ptr(), -1) };
    assert_eq!(id, 0);
}

#[test]
fn find_action_invalid_utf8_returns_zero() {
    let bad = [0xFF, 0xFE];
    let id = unsafe { acacia_input_find_action(0, bad.as_ptr(), bad.len() as i32) };
    assert_eq!(id, 0);
}

#[test]
fn find_action_no_world_returns_zero() {
    let name = b"Test/Jump";
    let id = unsafe { acacia_input_find_action(0, name.as_ptr(), name.len() as i32) };
    assert_eq!(id, 0);
}

#[test]
fn find_action_with_world_finds_interned_action() {
    let (mut world, expected_id) = setup_world_with_action("Jump");
    enter_world(&mut world, |_| {
        let name = b"Test/Jump";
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
    let count = unsafe { acacia_input_read_history(0, 1, 1.0, std::ptr::null_mut(), 0) };
    assert_eq!(count, 0);
}

#[test]
fn read_history_negative_capacity_returns_zero() {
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
