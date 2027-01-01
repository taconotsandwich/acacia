// --- keyboard ---

#[test]
fn keyboard_is_down_null_returns_false() {
    // SAFETY: `key_len` is 0, the documented case in which `key_ptr` may be null, so the export
    // forms an empty key without reading the pointer.
    let result = unsafe { acacia_input_keyboard_is_down(std::ptr::null(), 0) };
    assert_eq!(result, FfiBool::FALSE);
}

#[test]
fn keyboard_is_down_no_world_returns_false() {
    let key = b"Space";
    // SAFETY: `key` borrows the static literal `Space` and its exact 5-byte length is passed as
    // `key_len`, so the read stays inside it.
    let result = unsafe { acacia_input_keyboard_is_down(key.as_ptr(), key.len() as i32) };
    assert_eq!(result, FfiBool::FALSE);
}

#[test]
fn keyboard_is_held_null_returns_false() {
    // SAFETY: A zero `key_len` is allowed with any `key_ptr`, null included, so
    // `acacia_input_keyboard_is_held` reads nothing.
    let result = unsafe { acacia_input_keyboard_is_held(std::ptr::null(), 0) };
    assert_eq!(result, FfiBool::FALSE);
}

#[test]
fn keyboard_is_up_null_returns_false() {
    // SAFETY: `acacia_input_keyboard_is_up` documents `key_len == 0` as needing no readable bytes,
    // so the null pointer is never read.
    let result = unsafe { acacia_input_keyboard_is_up(std::ptr::null(), 0) };
    assert_eq!(result, FfiBool::FALSE);
}

#[test]
fn keyboard_exports_read_a_key_through_press_hold_and_release() {
    let read = |name: &[u8]| {
        // SAFETY: `name` is a live slice and its own length is passed with it.
        unsafe {
            (
                acacia_input_keyboard_is_down(name.as_ptr(), name.len() as i32),
                acacia_input_keyboard_is_held(name.as_ptr(), name.len() as i32),
                acacia_input_keyboard_is_up(name.as_ptr(), name.len() as i32),
            )
        }
    };
    let (yes, no) = (FfiBool::TRUE, FfiBool::FALSE);
    let mut world = setup_world_with_input();
    enter_world(&mut world, |scope| {
        let mut drive = |keys: &[&str]| {
            scope.with_mut(|world| {
                InputState::of_mut(&mut world.resource_mut::<Input>()).drive_keyboard_held(keys);
            });
        };
        drive(&["Space"]);
        assert_eq!(read(b"Space"), (yes, yes, no));
        assert_eq!(read(b"Enter"), (no, no, no));
        assert_eq!(read(b"NotAKey"), (no, no, no));
        drive(&["Space"]);
        assert_eq!(read(b"Space"), (no, yes, no));
        drive(&[]);
        assert_eq!(read(b"Space"), (no, no, yes));
    })
    .expect("no world is bound");
}

// --- mouse ---

#[test]
fn mouse_is_down_null_returns_false() {
    // SAFETY: `button_len` is 0, which the contract allows with any pointer, so the null
    // `button_ptr` is never read.
    let result = unsafe { acacia_input_mouse_is_down(std::ptr::null(), 0) };
    assert_eq!(result, FfiBool::FALSE);
}

#[test]
fn mouse_position_null_returns_invalid_argument() {
    let status = acacia_input_mouse_position(Out::null());
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn mouse_position_no_world_writes_zero() {
    let mut v = FfiVec2 { x: 99.0, y: 99.0 };
    let status = acacia_input_mouse_position(Out::from(&mut v));
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(v.x, 0.0);
    assert_eq!(v.y, 0.0);
}

#[test]
fn mouse_delta_null_returns_invalid_argument() {
    let status = acacia_input_mouse_delta(Out::null());
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn mouse_scroll_delta_null_returns_invalid_argument() {
    let status = acacia_input_mouse_scroll_delta(Out::null());
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn get_touch_null_out_returns_zero_and_names_the_argument() {
    assert_eq!(acacia_input_get_touch(0, Out::null()), 0);
    assert_eq!(
        acacia_scripting_core::error_buffer::peek_last_error(),
        "out_touch: null pointer"
    );
}

// --- system ---

#[test]
fn active_scheme_no_world_returns_zero() {
    // SAFETY: A null `out_ptr` is the documented length query, so `acacia_input_active_scheme`
    // writes no scheme bytes.
    let len = unsafe { acacia_input_active_scheme(0, std::ptr::null_mut(), 0) };
    assert_eq!(len, 0);
}

#[test]
fn active_scheme_with_world_no_scheme_returns_zero() {
    let mut world = setup_world_with_input();
    enter_world(&mut world, |_| {
        // SAFETY: With `out_ptr` null, as the contract allows, the export only reports the length
        // and writes nothing.
        let len = unsafe { acacia_input_active_scheme(0, std::ptr::null_mut(), 0) };
        assert_eq!(len, 0);
    })
    .expect("no world is bound");
}

#[test]
fn has_keyboard_returns_true() {
    let mut world = setup_world_with_input();
    InputState::of_mut(&mut world.resource_mut::<Input>()).add_provider(Box::new(
        acacia_input::provider::MockProvider::with_keyboard_and_mouse(),
    ));
    enter_world(&mut world, |_| {
        assert_eq!(acacia_input_has_keyboard(), FfiBool::TRUE);
    })
    .expect("no world is bound");
}

#[test]
fn has_mouse_returns_true() {
    let mut world = setup_world_with_input();
    InputState::of_mut(&mut world.resource_mut::<Input>()).add_provider(Box::new(
        acacia_input::provider::MockProvider::with_keyboard_and_mouse(),
    ));
    enter_world(&mut world, |_| {
        assert_eq!(acacia_input_has_mouse(), FfiBool::TRUE);
    })
    .expect("no world is bound");
}

// --- provider device descriptors ---

#[test]
fn device_descriptors_read_provider_devices_and_controls() {
    let mut world = World::new();
    let mut input = InputState::new();
    input.set_provider(Box::new(
        acacia_input::provider::MockProvider::with_keyboard_and_mouse(),
    ));
    world.insert_resource(input.into_input());
    enter_world(&mut world, |_| {
        assert_eq!(acacia_input_device_count(), 2);
        let keyboard_id = acacia_input_device_id(0);
        assert_ne!(keyboard_id, u32::MAX);

        let mut device_type = [0u8; 32];
        let type_len =
            // SAFETY: `device_type` is a live 32-byte array on this frame and 32 is passed as its
            // capacity, so the copy stays inside it.
            unsafe { acacia_input_device_type(keyboard_id, device_type.as_mut_ptr(), 32) };
        assert_eq!(&device_type[..type_len as usize], b"Keyboard");

        let control_count = acacia_input_device_control_count(keyboard_id);
        assert!(control_count > 0);
        let mut control_name = [0u8; 32];
        // SAFETY: `control_name` is a live 32-byte array and 32 is passed as `out_capacity`, so the
        // control name copy is bounded by it.
        let control_len = unsafe {
            acacia_input_device_control_name(keyboard_id, 0, control_name.as_mut_ptr(), 32)
        };
        assert_eq!(&control_name[..control_len as usize], b"Space");
        assert_eq!(acacia_input_device_control_value_kind(keyboard_id, 0), 1);
        assert_eq!(
            acacia_input_device_control_binding_kind(keyboard_id, 0),
            acacia_input::engine::input_control_binding_kind_number(acacia_input::InputControlBindingKind::Button)
        );
    })
    .expect("no world is bound");
}

#[test]
fn device_descriptors_report_custom_value_type_id() {
    let type_id = acacia_input::custom_value_type_id("HandJoint");
    let mut world = World::new();
    let mut input = InputState::new();
    input.set_provider(Box::new(StaticProvider {
        devices: vec![acacia_input::provider::InputDeviceDescription {
            id: InputDeviceId(7),
            layout: "XRController".into(),
            name: "XR Left".to_string(),
            platform_user: None,
            controls: vec![acacia_input::provider::ControlInfo::typed(
                "Joint",
                acacia_input::InputControlBindingKind::None,
                acacia_input::InputValueKind::Custom("HandJoint".to_string()),
            )],
        }],
    }));
    world.insert_resource(input.into_input());
    enter_world(&mut world, |_| {
        assert_eq!(acacia_input_device_count(), 1);
        assert_eq!(acacia_input_device_control_value_kind(7, 0), 255);
        assert_eq!(acacia_input_device_control_value_type_id(7, 0), type_id);
        assert_eq!(acacia_input_device_control_binding_kind(7, 0), 0);
    })
    .expect("no world is bound");
}

#[test]
fn device_descriptor_invalid_indices_return_empty_values() {
    let mut world = setup_world_with_input();
    enter_world(&mut world, |_| {
        assert_eq!(acacia_input_device_id(-1), u32::MAX);
        assert_eq!(acacia_input_device_control_count(999), 0);
        assert_eq!(acacia_input_device_control_value_kind(999, 0), 0);
        assert_eq!(acacia_input_device_control_binding_kind(999, 0), 0);
        assert_eq!(acacia_input_device_control_value_type_id(999, 0), 0);
    })
    .expect("no world is bound");
}

// --- raw control read ---

#[test]
fn read_control_null_out_returns_invalid_argument() {
    let path = b"Keyboard/Space";
    // SAFETY: `path` borrows the static literal `Keyboard/Space` and its exact length is passed as
    // `path_len`; the export checks the null out slot.
    let status =
        unsafe { acacia_input_read_control(path.as_ptr(), path.len() as i32, Out::null()) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn read_control_custom_provider_path_returns_tagged_value() {
    let mut world = setup_world_with_input();
    {
        let mut input = world.resource_mut::<Input>();
let input = InputState::of_mut(&mut input);
        let event = QueuedInputEvent {
            device_id: InputDeviceId(42),
            control_path: "VRController/Left/Trigger".into(),
            value: InputValue::Axis(0.75),
        }
        .intern(&mut input.interner);
        acacia_input::plugin::process_raw_event(&event, &mut input.raw_state, &input.interner);
    }
    enter_world(&mut world, |_| {
        let path = b"VRController/Left/Trigger";
        let mut value = unwritten_control_value();
        // SAFETY: `path` borrows a static literal passed with its exact length, and `value` is a
        // local borrowed exclusively for the out slot.
        let status = unsafe {
            acacia_input_read_control(path.as_ptr(), path.len() as i32, Out::from(&mut value))
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(value.value_type, 2);
        assert!((value.value_f0 - 0.75).abs() < 1e-6);
        assert_eq!(value.value_f1, 0.0);
    })
    .expect("no world is bound");
}

#[test]
fn read_control_custom_provider_path_returns_payload() {
    let mut world = setup_world_with_input();
    let type_id = acacia_input::custom_value_type_id("HandJoint");
    let schema_hash;
    {
        let mut input = world.resource_mut::<Input>();
let input = InputState::of_mut(&mut input);
        register_four_byte_custom_schema(input, "HandJoint");
        schema_hash = input.action_maps.custom_value_schema_hash(type_id);
        let event = QueuedInputEvent {
            device_id: InputDeviceId(42),
            control_path: "XRController/Left/Joint".into(),
            value: InputValue::custom(type_id, schema_hash, [5, 6, 7, 8]),
        }
        .intern(&mut input.interner);
        acacia_input::plugin::process_raw_event(&event, &mut input.raw_state, &input.interner);
    }
    enter_world(&mut world, |_| {
        let path = b"XRController/Left/Joint";
        let mut value = unwritten_control_value();
        // SAFETY: `path` borrows the static literal `XRController/Left/Joint` with its exact byte
        // length, and the result goes to the local `value` slot through its exclusive borrow.
        let status = unsafe {
            acacia_input_read_control(path.as_ptr(), path.len() as i32, Out::from(&mut value))
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(value.value_type, 255);
        assert_eq!(value.custom_type_id, type_id);
        assert_eq!(value.custom_schema_hash, schema_hash);
        assert_eq!(value.custom_actuated, 1);
        assert_eq!(value.payload_len, 4);

        let mut payload = [0u8; 4];
        let mut required = -1;
        // SAFETY: `path` is a static literal passed with its exact length, and `payload` is a live
        // 4-byte array passed with `payload.len()`, so the read and the payload copy stay in
        // bounds.
        let status = unsafe {
            acacia_input_read_control_custom(
                path.as_ptr(),
                path.len() as i32,
                type_id,
                schema_hash,
                payload.as_mut_ptr(),
                payload.len() as i32,
                Out::from(&mut required),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(required, 4);
        assert_eq!(payload, [5, 6, 7, 8]);
    })
    .expect("no world is bound");
}

#[test]
fn read_control_custom_distinguishes_empty_payload_from_missing_value() {
    let mut world = setup_world_with_input();
    let type_id = acacia_input::custom_value_type_id("Marker");
    let schema_hash;
    {
        let mut input = world.resource_mut::<Input>();
let input = InputState::of_mut(&mut input);
        register_zero_byte_custom_schema(input, "Marker");
        schema_hash = input.action_maps.custom_value_schema_hash(type_id);
    }
    let path = b"XRController/Left/Marker";
    enter_world(&mut world, |_| {
        let mut required = -1;
        // SAFETY: `path` is a static literal with its exact length, and a null `out_ptr` is the
        // size query `acacia_input_read_control_custom` documents, so only `required` is written.
        let status = unsafe {
            acacia_input_read_control_custom(
                path.as_ptr(),
                path.len() as i32,
                type_id,
                schema_hash,
                std::ptr::null_mut(),
                0,
                Out::from(&mut required),
            )
        };
        assert_eq!(status, StatusCode::ComponentNotFound);
        assert_eq!(required, 0);
    })
    .expect("no world is bound");
    {
        let mut input = world.resource_mut::<Input>();
let input = InputState::of_mut(&mut input);
        let event = QueuedInputEvent {
            device_id: InputDeviceId(42),
            control_path: "XRController/Left/Marker".into(),
            value: InputValue::custom(type_id, schema_hash, []),
        }
        .intern(&mut input.interner);
        acacia_input::plugin::process_raw_event(&event, &mut input.raw_state, &input.interner);
    }
    enter_world(&mut world, |_| {
        let mut required = -1;
        // SAFETY: `path` still borrows the same static literal with its exact length, and the null
        // `out_ptr` makes this a size query that writes no payload bytes, only `required`.
        let status = unsafe {
            acacia_input_read_control_custom(
                path.as_ptr(),
                path.len() as i32,
                type_id,
                schema_hash,
                std::ptr::null_mut(),
                0,
                Out::from(&mut required),
            )
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(required, 0);
    })
    .expect("no world is bound");
}

#[test]
fn read_control_custom_provider_path_returns_vector3() {
    let mut world = setup_world_with_input();
    {
        let mut input = world.resource_mut::<Input>();
let input = InputState::of_mut(&mut input);
        let event = QueuedInputEvent {
            device_id: InputDeviceId(42),
            control_path: "XRController/Left/Velocity".into(),
            value: InputValue::Vector3(Vector3::new(1.0, 2.0, 3.0)),
        }
        .intern(&mut input.interner);
        acacia_input::plugin::process_raw_event(&event, &mut input.raw_state, &input.interner);
    }
    enter_world(&mut world, |_| {
        let path = b"XRController/Left/Velocity";
        let mut value = unwritten_control_value();
        // SAFETY: `path` borrows the static literal `XRController/Left/Velocity` with its exact
        // byte length; the result lands in the local `value` slot.
        let status = unsafe {
            acacia_input_read_control(path.as_ptr(), path.len() as i32, Out::from(&mut value))
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(value.value_type, 4);
        assert_eq!(value.value_f0, 1.0);
        assert_eq!(value.value_f1, 2.0);
        assert_eq!(value.value_f2, 3.0);
    })
    .expect("no world is bound");
}

#[test]
fn read_control_mouse_scroll_delta_uses_public_control_name() {
    let mut world = setup_world_with_input();
    {
        let mut input = world.resource_mut::<Input>();
let input = InputState::of_mut(&mut input);
        let event = QueuedInputEvent {
            device_id: InputDeviceId(1),
            control_path: "Mouse/ScrollDelta".into(),
            value: InputValue::Vector2(Vector2::new(0.0, 2.0)),
        }
        .intern(&mut input.interner);
        acacia_input::plugin::process_raw_event(&event, &mut input.raw_state, &input.interner);
    }
    enter_world(&mut world, |_| {
        let path = b"Mouse/ScrollDelta";
        let mut value = unwritten_control_value();
        // SAFETY: `path` borrows the static literal `Mouse/ScrollDelta` and its exact length is
        // passed as `path_len`; `value` is an exclusively borrowed local slot.
        let status = unsafe {
            acacia_input_read_control(path.as_ptr(), path.len() as i32, Out::from(&mut value))
        };
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(value.value_type, 3);
        assert_eq!(value.value_f0, 0.0);
        assert_eq!(value.value_f1, 2.0);
    })
    .expect("no world is bound");
}

#[test]
fn device_connected_layout_edge_and_test_world_haptics() {
    let mut world = setup_world_with_input();
    world.insert_resource(crate::test_haptics::HapticLog::default());
    let frame = br#"{"devices":[{"id":5,"layout":"TestPad","name":"Pad"}],
        "events":[{"device":5,"path":"Gamepad/South","button":true}]}"#;
    enter_world(&mut world, |_| {
        // SAFETY: `frame` borrows static JSON bytes of exact length `frame.len()`.
        let status = unsafe { acacia_input_test_world_device_frame(frame.as_ptr(), frame.len() as i32) };
        assert_eq!(status, StatusCode::Ok);

        assert_eq!(acacia_input_device_connected(5), 1);
        assert_eq!(acacia_input_device_connected(999), 0);

        let layout_id = acacia_input_device_layout(5);
        assert_ne!(layout_id, 0);
        let mut buf = [0u8; 32];
        // SAFETY: `buf` holds 32 writable bytes matching capacity 32.
        let layout_len = unsafe { acacia_input_interned_name(layout_id, 0, buf.as_mut_ptr(), 32) };
        assert_eq!(&buf[..layout_len as usize], b"TestPad");

        let south = b"Gamepad/South";
        // SAFETY: `south` borrows static bytes of exact length `south.len()`.
        let south_id = unsafe { acacia_input_intern_name(1, south.as_ptr(), south.len() as i32) };
        assert_ne!(south_id, 0);
        assert_eq!(acacia_input_device_control_edge(5, south_id, 1), 1);
        assert_eq!(acacia_input_device_control_edge(5, south_id, 2), 0);

        assert_eq!(acacia_input_pair_device(0, 5), StatusCode::Ok);
        assert_eq!(acacia_input_user_rumble(0, 0.25, 0.75, 0.5), StatusCode::Ok);
        assert_eq!(acacia_input_test_world_poll_providers(), StatusCode::Ok);

        let mut haptics = [0u8; 256];
        // SAFETY: `haptics` holds 256 writable bytes matching capacity 256.
        let haptics_len = unsafe { acacia_input_test_world_haptics(haptics.as_mut_ptr(), 256) };
        let haptics_json = std::str::from_utf8(&haptics[..haptics_len as usize]).expect("utf8 haptics log");
        assert!(haptics_json.contains("\"Low\":0.25"), "missing start log: {haptics_json}");
        assert!(haptics_json.contains("\"Stopped\":false"), "missing start flag: {haptics_json}");
    })
    .expect("no world is bound");
}

#[test]
fn test_world_frames_carry_sensor_values_and_refuse_two_values_in_one_event() {
    let mut world = setup_world_with_input();
    let frame = br#"{"devices":[{"id":6,"layout":"Gyroscope","name":"Gyro"},
        {"id":7,"layout":"AttitudeSensor","name":"Attitude"}],
        "events":[{"device":6,"path":"Gyroscope/AngularVelocity","vector3":[1,2,3]},
        {"device":7,"path":"AttitudeSensor/Attitude","quaternion":[0,0,0.6,0.8]}]}"#;
    let twice = br#"{"devices":[{"id":6,"layout":"Gyroscope","name":"Gyro"}],
        "events":[{"device":6,"path":"Gyroscope/AngularVelocity","vector3":[1,2,3],"axis":1}]}"#;
    let none = br#"{"devices":[{"id":6,"layout":"Gyroscope","name":"Gyro"}],
        "events":[{"device":6,"path":"Gyroscope/AngularVelocity"}]}"#;
    enter_world(&mut world, |_| {
        // SAFETY: `frame` borrows static JSON bytes of exact length `frame.len()`.
        let status = unsafe { acacia_input_test_world_device_frame(frame.as_ptr(), frame.len() as i32) };
        assert_eq!(status, StatusCode::Ok);
        let read = |device: u32, path: &[u8]| {
            // SAFETY: `path` borrows static bytes of exact length `path.len()`.
            let id = unsafe { acacia_input_intern_name(1, path.as_ptr(), path.len() as i32) };
            let mut value = unwritten_control_value();
            assert_eq!(acacia_input_read_device_control(device, id, Out::from(&mut value)), StatusCode::Ok);
            value
        };
        let angular = read(6, b"Gyroscope/AngularVelocity");
        assert_eq!(angular.value_type, 4);
        assert_eq!([angular.value_f0, angular.value_f1, angular.value_f2], [1.0, 2.0, 3.0]);
        let attitude = read(7, b"AttitudeSensor/Attitude");
        assert_eq!(attitude.value_type, 5);
        assert_eq!(
            [attitude.value_f0, attitude.value_f1, attitude.value_f2, attitude.value_f3],
            [0.0, 0.0, 0.6, 0.8]
        );
        for refused in [&twice[..], &none[..]] {
            // SAFETY: `refused` borrows static JSON bytes of exact length `refused.len()`.
            let status = unsafe { acacia_input_test_world_device_frame(refused.as_ptr(), refused.len() as i32) };
            assert_eq!(status, StatusCode::InvalidArgument);
        }
    })
    .expect("no world is bound");
}

#[test]
fn motion_sensor_exports_toggle_opt_in_and_validate_arguments() {
    let mut world = setup_world_with_input();
    enter_world(&mut world, |_| {
        let mut enabled = 99u8;
        assert_eq!(acacia_input_motion_sensors_get_enabled(Out::from(&mut enabled)), StatusCode::Ok);
        assert_eq!(enabled, 0);
        assert_eq!(acacia_input_motion_sensors_set_enabled(2), StatusCode::InvalidArgument);
        assert_eq!(acacia_input_motion_sensors_set_enabled(1), StatusCode::Ok);
        assert_eq!(acacia_input_motion_sensors_get_enabled(Out::from(&mut enabled)), StatusCode::Ok);
        assert_eq!(enabled, 1);
        let mut permission = 99u8;
        assert_eq!(acacia_input_motion_sensor_permission(Out::from(&mut permission)), StatusCode::Ok);
        assert_eq!(permission, acacia_input::MotionSensorPermission::Denied as u8);
        assert_eq!(acacia_input_motion_sensors_set_enabled(0), StatusCode::Ok);
        assert_eq!(acacia_input_motion_sensors_get_enabled(Out::from(&mut enabled)), StatusCode::Ok);
        assert_eq!(enabled, 0);
        assert_eq!(acacia_input_motion_sensors_get_enabled(Out::null()), StatusCode::InvalidArgument);
        assert_eq!(acacia_input_motion_sensor_permission(Out::null()), StatusCode::InvalidArgument);
    })
    .expect("no world is bound");
}

// --- push/pop context ---
