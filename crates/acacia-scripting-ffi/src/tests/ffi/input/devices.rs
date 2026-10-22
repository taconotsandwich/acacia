#[test]
fn consume_no_world_returns_error() {
    clear_world_ptr();
    assert_eq!(acacia_input_consume(1, 0), StatusCode::InternalError);
}

#[test]
fn consume_with_world_succeeds() {
    let mut world = setup_world_with_input();
    set_world_ptr(&mut world as *mut World);
    assert_eq!(acacia_input_consume(1, 0), StatusCode::Ok);
    clear_world_ptr();
}

// --- keyboard ---

#[test]
fn keyboard_is_down_null_returns_false() {
    let result = unsafe { acacia_input_keyboard_is_down(std::ptr::null(), 0) };
    assert_eq!(result, FfiBool::FALSE);
}

#[test]
fn keyboard_is_down_no_world_returns_false() {
    clear_world_ptr();
    let key = b"Space";
    let result = unsafe { acacia_input_keyboard_is_down(key.as_ptr(), key.len() as i32) };
    assert_eq!(result, FfiBool::FALSE);
}

#[test]
fn keyboard_is_held_null_returns_false() {
    let result = unsafe { acacia_input_keyboard_is_held(std::ptr::null(), 0) };
    assert_eq!(result, FfiBool::FALSE);
}

#[test]
fn keyboard_is_up_null_returns_false() {
    let result = unsafe { acacia_input_keyboard_is_up(std::ptr::null(), 0) };
    assert_eq!(result, FfiBool::FALSE);
}

// --- mouse ---

#[test]
fn mouse_is_down_null_returns_false() {
    let result = unsafe { acacia_input_mouse_is_down(std::ptr::null(), 0) };
    assert_eq!(result, FfiBool::FALSE);
}

#[test]
fn mouse_position_null_returns_invalid_argument() {
    let status = unsafe { acacia_input_mouse_position(std::ptr::null_mut()) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn mouse_position_no_world_writes_zero() {
    clear_world_ptr();
    let mut v = FfiVec2 { x: 99.0, y: 99.0 };
    let status = unsafe { acacia_input_mouse_position(&mut v as *mut FfiVec2) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(v.x, 0.0);
    assert_eq!(v.y, 0.0);
}

#[test]
fn mouse_delta_null_returns_invalid_argument() {
    let status = unsafe { acacia_input_mouse_delta(std::ptr::null_mut()) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn mouse_scroll_delta_null_returns_invalid_argument() {
    let status = unsafe { acacia_input_mouse_scroll_delta(std::ptr::null_mut()) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn mouse_locked_no_world_returns_false() {
    clear_world_ptr();
    assert_eq!(acacia_input_mouse_locked(), FfiBool::FALSE);
}

#[test]
fn mouse_visible_no_world_returns_true() {
    clear_world_ptr();
    assert_eq!(acacia_input_mouse_visible(), FfiBool::TRUE);
}

// --- gamepad ---

#[test]
fn gamepad_count_no_world_returns_zero() {
    clear_world_ptr();
    assert_eq!(acacia_input_gamepad_count(), 0);
}

#[test]
fn gamepad_is_connected_negative_index_returns_false() {
    assert_eq!(acacia_input_gamepad_is_connected(-1), FfiBool::FALSE);
}

#[test]
fn gamepad_is_connected_no_world_returns_false() {
    clear_world_ptr();
    assert_eq!(acacia_input_gamepad_is_connected(0), FfiBool::FALSE);
}

#[test]
fn gamepad_name_no_world_returns_zero() {
    clear_world_ptr();
    let len = unsafe { acacia_input_gamepad_name(0, std::ptr::null_mut(), 0) };
    assert_eq!(len, 0);
}

#[test]
fn gamepad_model_negative_index_returns_generic() {
    assert_eq!(acacia_input_gamepad_model(-1), FfiGamepadModel::GENERIC);
}

#[test]
fn gamepad_is_down_negative_index_returns_false() {
    let btn = b"South";
    let result = unsafe { acacia_input_gamepad_is_down(-1, btn.as_ptr(), btn.len() as i32) };
    assert_eq!(result, FfiBool::FALSE);
}

#[test]
fn gamepad_axis_negative_index_returns_zero() {
    let axis = b"LeftStickX";
    let result = unsafe { acacia_input_gamepad_axis(-1, axis.as_ptr(), axis.len() as i32) };
    assert_eq!(result, 0.0);
}

// --- system ---

#[test]
fn active_scheme_no_world_returns_zero() {
    clear_world_ptr();
    let len = unsafe { acacia_input_active_scheme(std::ptr::null_mut(), 0) };
    assert_eq!(len, 0);
}

#[test]
fn active_scheme_with_world_no_scheme_returns_zero() {
    let mut world = setup_world_with_input();
    set_world_ptr(&mut world as *mut World);
    let len = unsafe { acacia_input_active_scheme(std::ptr::null_mut(), 0) };
    assert_eq!(len, 0);
    clear_world_ptr();
}

#[test]
fn has_keyboard_returns_true() {
    let mut world = setup_world_with_input();
    world.resource_mut::<InputResource>().add_provider(Box::new(
        acacia_input::provider::MockProvider::with_keyboard_and_mouse(),
    ));
    set_world_ptr(&mut world);
    assert_eq!(acacia_input_has_keyboard(), FfiBool::TRUE);
    clear_world_ptr();
}

#[test]
fn has_mouse_returns_true() {
    let mut world = setup_world_with_input();
    world.resource_mut::<InputResource>().add_provider(Box::new(
        acacia_input::provider::MockProvider::with_keyboard_and_mouse(),
    ));
    set_world_ptr(&mut world);
    assert_eq!(acacia_input_has_mouse(), FfiBool::TRUE);
    clear_world_ptr();
}

// --- provider device descriptors ---

#[test]
fn device_descriptors_read_provider_devices_and_controls() {
    let mut world = World::new();
    let mut input = InputResource::new();
    input.set_provider(Box::new(
        acacia_input::provider::MockProvider::with_keyboard_and_mouse(),
    ));
    world.insert_resource(input);
    set_world_ptr(&mut world as *mut World);

    assert_eq!(acacia_input_device_count(), 2);
    let keyboard_id = acacia_input_device_id(0);
    assert_ne!(keyboard_id, u32::MAX);

    let mut device_type = [0u8; 32];
    let type_len = unsafe { acacia_input_device_type(keyboard_id, device_type.as_mut_ptr(), 32) };
    assert_eq!(&device_type[..type_len as usize], b"Keyboard");

    let control_count = acacia_input_device_control_count(keyboard_id);
    assert!(control_count > 0);
    let mut control_name = [0u8; 32];
    let control_len =
        unsafe { acacia_input_device_control_name(keyboard_id, 0, control_name.as_mut_ptr(), 32) };
    assert_eq!(&control_name[..control_len as usize], b"Space");
    assert_eq!(acacia_input_device_control_value_kind(keyboard_id, 0), 1);
    assert_eq!(
        acacia_input_device_control_binding_kind(keyboard_id, 0),
        acacia_input::ControlBindingKind::Button.ffi_kind()
    );

    clear_world_ptr();
}

#[test]
fn device_descriptors_report_custom_value_type_id() {
    let type_id = acacia_input::custom_value_type_id("HandJoint");
    let mut world = World::new();
    let mut input = InputResource::new();
    input.set_provider(Box::new(StaticProvider {
        devices: vec![acacia_input::provider::DeviceInfo {
            id: DeviceId(7),
            device_type: "XRController",
            name: "XR Left".to_string(),
            controls: vec![acacia_input::provider::ControlInfo::typed(
                "Joint",
                acacia_input::ControlBindingKind::None,
                acacia_input::ActionValueType::Custom("HandJoint".to_string()),
            )],
        }],
    }));
    world.insert_resource(input);
    set_world_ptr(&mut world as *mut World);

    assert_eq!(acacia_input_device_count(), 1);
    assert_eq!(acacia_input_device_control_value_kind(7, 0), 255);
    assert_eq!(acacia_input_device_control_value_type_id(7, 0), type_id);
    assert_eq!(acacia_input_device_control_binding_kind(7, 0), 0);

    clear_world_ptr();
}

#[test]
fn device_descriptor_invalid_indices_return_empty_values() {
    let mut world = setup_world_with_input();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(acacia_input_device_id(-1), u32::MAX);
    assert_eq!(acacia_input_device_control_count(999), 0);
    assert_eq!(acacia_input_device_control_value_kind(999, 0), 0);
    assert_eq!(acacia_input_device_control_binding_kind(999, 0), 0);
    assert_eq!(acacia_input_device_control_value_type_id(999, 0), 0);

    clear_world_ptr();
}

// --- raw control read ---

#[test]
fn read_control_null_out_returns_invalid_argument() {
    let path = b"Keyboard/Space";
    let status = unsafe {
        acacia_input_read_control(path.as_ptr(), path.len() as i32, std::ptr::null_mut())
    };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn read_control_custom_provider_path_returns_tagged_value() {
    let mut world = setup_world_with_input();
    {
        let input = world.resource_mut::<InputResource>();
        acacia_input::plugin::process_raw_event(
            &RawInputEvent {
                device_id: DeviceId(42),
                control_path: "VRController/Left/Trigger".to_string(),
                value: ActionValue::Axis(0.75),
            },
            &mut input.raw_state,
            &mut input.interner,
        );
    }
    set_world_ptr(&mut world as *mut World);

    let path = b"VRController/Left/Trigger";
    let mut value = FfiControlValue {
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
        payload_len: 0,
    };
    let status = unsafe { acacia_input_read_control(path.as_ptr(), path.len() as i32, &mut value) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(value.value_type, 2);
    assert!((value.value_f0 - 0.75).abs() < 1e-6);
    assert_eq!(value.value_f1, 0.0);

    clear_world_ptr();
}

#[test]
fn read_control_custom_provider_path_returns_payload() {
    let mut world = setup_world_with_input();
    let type_id = acacia_input::custom_value_type_id("HandJoint");
    let schema_hash;
    {
        let input = world.resource_mut::<InputResource>();
        register_four_byte_custom_schema(input, "HandJoint");
        schema_hash = input.action_maps.custom_value_schema_hash(type_id);
        acacia_input::plugin::process_raw_event(
            &RawInputEvent {
                device_id: DeviceId(42),
                control_path: "XRController/Left/Joint".to_string(),
                value: ActionValue::custom(type_id, schema_hash, [5, 6, 7, 8]),
            },
            &mut input.raw_state,
            &mut input.interner,
        );
    }
    set_world_ptr(&mut world as *mut World);

    let path = b"XRController/Left/Joint";
    let mut value = FfiControlValue {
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
        payload_len: 0,
    };
    let status = unsafe { acacia_input_read_control(path.as_ptr(), path.len() as i32, &mut value) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(value.value_type, 255);
    assert_eq!(value.custom_type_id, type_id);
    assert_eq!(value.custom_schema_hash, schema_hash);
    assert_eq!(value.custom_actuated, 1);
    assert_eq!(value.payload_len, 4);

    let mut payload = [0u8; 4];
    let mut required = -1;
    let status = unsafe {
        acacia_input_read_control_custom(
            path.as_ptr(),
            path.len() as i32,
            type_id,
            schema_hash,
            payload.as_mut_ptr(),
            payload.len() as i32,
            &mut required,
        )
    };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(required, 4);
    assert_eq!(payload, [5, 6, 7, 8]);

    clear_world_ptr();
}

#[test]
fn read_control_custom_distinguishes_empty_payload_from_missing_value() {
    let mut world = setup_world_with_input();
    let type_id = acacia_input::custom_value_type_id("Marker");
    let schema_hash;
    {
        let input = world.resource_mut::<InputResource>();
        register_zero_byte_custom_schema(input, "Marker");
        schema_hash = input.action_maps.custom_value_schema_hash(type_id);
    }
    set_world_ptr(&mut world as *mut World);

    let path = b"XRController/Left/Marker";
    let mut required = -1;
    let status = unsafe {
        acacia_input_read_control_custom(
            path.as_ptr(),
            path.len() as i32,
            type_id,
            schema_hash,
            std::ptr::null_mut(),
            0,
            &mut required,
        )
    };
    assert_eq!(status, StatusCode::ComponentNotFound);
    assert_eq!(required, 0);

    clear_world_ptr();
    {
        let input = world.resource_mut::<InputResource>();
        acacia_input::plugin::process_raw_event(
            &RawInputEvent {
                device_id: DeviceId(42),
                control_path: "XRController/Left/Marker".to_string(),
                value: ActionValue::custom(type_id, schema_hash, []),
            },
            &mut input.raw_state,
            &mut input.interner,
        );
    }
    set_world_ptr(&mut world as *mut World);

    required = -1;
    let status = unsafe {
        acacia_input_read_control_custom(
            path.as_ptr(),
            path.len() as i32,
            type_id,
            schema_hash,
            std::ptr::null_mut(),
            0,
            &mut required,
        )
    };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(required, 0);

    clear_world_ptr();
}

#[test]
fn read_control_custom_provider_path_returns_vector3() {
    let mut world = setup_world_with_input();
    {
        let input = world.resource_mut::<InputResource>();
        acacia_input::plugin::process_raw_event(
            &RawInputEvent {
                device_id: DeviceId(42),
                control_path: "XRController/Left/Velocity".to_string(),
                value: ActionValue::Vector3([1.0, 2.0, 3.0]),
            },
            &mut input.raw_state,
            &mut input.interner,
        );
    }
    set_world_ptr(&mut world as *mut World);

    let path = b"XRController/Left/Velocity";
    let mut value = ffi_control_value_none();
    let status = unsafe { acacia_input_read_control(path.as_ptr(), path.len() as i32, &mut value) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(value.value_type, 4);
    assert_eq!(value.value_f0, 1.0);
    assert_eq!(value.value_f1, 2.0);
    assert_eq!(value.value_f2, 3.0);

    clear_world_ptr();
}

#[test]
fn read_control_mouse_scroll_delta_uses_public_control_name() {
    let mut world = setup_world_with_input();
    {
        let input = world.resource_mut::<InputResource>();
        acacia_input::plugin::process_raw_event(
            &RawInputEvent {
                device_id: DeviceId(1),
                control_path: "Mouse/ScrollDelta".to_string(),
                value: ActionValue::Vector2([0.0, 2.0]),
            },
            &mut input.raw_state,
            &mut input.interner,
        );
    }
    set_world_ptr(&mut world as *mut World);

    let path = b"Mouse/ScrollDelta";
    let mut value = FfiControlValue {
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
        payload_len: 0,
    };
    let status = unsafe { acacia_input_read_control(path.as_ptr(), path.len() as i32, &mut value) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(value.value_type, 3);
    assert_eq!(value.value_f0, 0.0);
    assert_eq!(value.value_f1, 2.0);

    clear_world_ptr();
}

// --- push/pop context ---
