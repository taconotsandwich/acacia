fn fixture_device_id(path: &str) -> DeviceId {
    match path.split('/').next().unwrap() {
        "Keyboard" => DeviceId(0),
        "Mouse" => DeviceId(1),
        "XRController" => DeviceId(7),
        "Gamepad" => DeviceId(11),
        "TouchScreen" => DeviceId(12),
        "VRController" => DeviceId(13),
        "VR" => DeviceId(14),
        _ => panic!("test layout requires an explicit fixture device"),
    }
}

fn make_event(path: &str, value: ActionValue) -> RawInputEvent {
    RawInputEvent {
        device_id: fixture_device_id(path),
        control_path: path.to_owned(),
        value,
    }
}

fn test_input_devices() -> Vec<DeviceInfo> {
    let mut devices = MockProvider::with_keyboard_and_mouse().devices().to_vec();
    for (id, layout) in [
        (7, "XRController"),
        (11, "Gamepad"),
        (12, "TouchScreen"),
        (13, "VRController"),
        (14, "VR"),
    ] {
        devices.push(DeviceInfo {
            id: DeviceId(id),
            device_type: layout,
            name: layout.into(),
            platform_user: None,
            controls: Vec::new(),
        });
    }
    devices
}

fn custom_fixture_provider() -> MockProvider {
    MockProvider::with_devices(vec![DeviceInfo {
        id: DeviceId(7),
        device_type: "XRController",
        name: "Test custom input".into(),
        platform_user: None,
        controls: Vec::new(),
    }])
}
