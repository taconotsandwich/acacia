struct PlatformUserProvider {
    devices: Vec<InputDeviceDescription>,
    updates: std::collections::VecDeque<Option<PlatformUserId>>,
}

impl InputProvider for PlatformUserProvider {
    fn poll(
        &mut self,
        _events: &mut Vec<RawInputEvent>,
        _text_events: &mut Vec<TextInputEvent>,
        _controls: &mut ControlPathInterner,
    ) {
        if let Some(platform_user) = self.updates.pop_front() {
            self.devices[0].platform_user = platform_user;
        }
    }

    fn devices(&self) -> &[InputDeviceDescription] {
        &self.devices
    }

    fn set_haptics(&mut self, _device_id: InputDeviceId, _low: f32, _high: f32, _duration_secs: f32) {}

    fn stop_haptics(&mut self, _device_id: InputDeviceId) {}
}

#[test]
fn registry_refreshes_when_a_devices_platform_user_changes() {
    let updates = [PlatformUserId::new(7), PlatformUserId::new(8), None];
    let mut registry = InputProviderRegistry::new();
    registry.add(Box::new(PlatformUserProvider {
        devices: vec![InputDeviceDescription {
            id: InputDeviceId(17),
            layout: "Gamepad".into(),
            name: "Test pad".into(),
            platform_user: None,
            controls: vec![ControlInfo::new("South", InputControlBindingKind::Button)],
        }],
        updates: updates.into_iter().collect(),
    }));

    for platform_user in updates {
        registry.poll(&mut Vec::new(), &mut Vec::new(), &mut ControlPathInterner::new());
        assert_eq!(registry.devices()[0].platform_user, platform_user);
        assert!(!registry.refresh_devices());
    }
}
