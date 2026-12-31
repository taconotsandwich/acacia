use super::*;

#[test]
fn registry_skips_device_refresh_when_descriptors_are_unchanged() {
    let mut registry = InputProviderRegistry::new();
    registry.add(Box::new(MockProvider::with_keyboard_and_mouse()));
    let cached_ptr = registry.devices.as_ptr();
    let cached_capacity = registry.devices.capacity();

    assert!(!registry.refresh_devices());

    assert_eq!(registry.devices.as_ptr(), cached_ptr);
    assert_eq!(registry.devices.capacity(), cached_capacity);
    assert_eq!(registry.devices.len(), 2);
}

#[derive(Debug, PartialEq)]
enum HapticsCall {
    Start(InputDeviceId, f32, f32, f32),
    Stop(InputDeviceId),
    Triggers(InputDeviceId, f32, f32, f32),
    Effect(InputDeviceId, GamepadTrigger, InputTriggerEffect),
    LightBar(InputDeviceId, acacia_core::Color),
}

struct RumbleProvider {
    inner: MockProvider,
    calls: std::sync::Arc<std::sync::Mutex<Vec<HapticsCall>>>,
}

impl InputProvider for RumbleProvider {
    fn poll(
        &mut self,
        events: &mut Vec<RawInputEvent>,
        text: &mut Vec<TextInputEvent>,
        controls: &mut ControlPathInterner,
    ) {
        self.inner.poll(events, text, controls);
    }
    fn devices(&self) -> &[InputDeviceDescription] {
        self.inner.devices()
    }
    fn set_haptics(&mut self, device: InputDeviceId, low: f32, high: f32, duration: f32) {
        self.calls
            .lock()
            .unwrap()
            .push(HapticsCall::Start(device, low, high, duration));
    }
    fn stop_haptics(&mut self, device: InputDeviceId) {
        self.calls.lock().unwrap().push(HapticsCall::Stop(device));
    }
    fn set_trigger_haptics(&mut self, device: InputDeviceId, left: f32, right: f32, duration: f32) {
        self.calls
            .lock()
            .unwrap()
            .push(HapticsCall::Triggers(device, left, right, duration));
    }
    fn set_trigger_effect(&mut self, device: InputDeviceId, trigger: GamepadTrigger, effect: InputTriggerEffect) {
        self.calls
            .lock()
            .unwrap()
            .push(HapticsCall::Effect(device, trigger, effect));
    }
    fn set_light_bar_color(&mut self, device: InputDeviceId, color: acacia_core::Color) {
        self.calls.lock().unwrap().push(HapticsCall::LightBar(device, color));
    }
}

#[test]
fn haptics_are_routed_only_to_the_provider_that_owns_the_pad() {
    let mut registry = InputProviderRegistry::new();
    let first = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let second = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    for (id, calls) in [(InputDeviceId(10), first.clone()), (InputDeviceId(20), second.clone())] {
        registry.add(Box::new(RumbleProvider {
            inner: MockProvider::with_devices(vec![InputDeviceDescription {
                id,
                layout: "Gamepad".into(),
                name: "Test pad".to_string(),
                platform_user: None,
                controls: Vec::new(),
            }]),
            calls,
        }));
    }
    let effect = InputTriggerEffect::Resistance {
        start: 0.25,
        strength: 0.5,
    };
    let color = acacia_core::Color::new(0.0, 0.5, 1.0, 1.0);
    for device in [InputDeviceId(20), InputDeviceId(99)] {
        registry.set_haptics(device, 0.25, 0.75, 0.5);
        registry.stop_haptics(device);
        registry.set_trigger_haptics(device, 0.5, 1.0, 0.25);
        registry.set_trigger_effect(device, GamepadTrigger::Right, effect);
        registry.set_light_bar_color(device, color);
    }
    assert!(first.lock().unwrap().is_empty());
    let device = InputDeviceId(20);
    assert_eq!(
        *second.lock().unwrap(),
        [
            HapticsCall::Start(device, 0.25, 0.75, 0.5),
            HapticsCall::Stop(device),
            HapticsCall::Triggers(device, 0.5, 1.0, 0.25),
            HapticsCall::Effect(device, GamepadTrigger::Right, effect),
            HapticsCall::LightBar(device, color),
        ]
    );
}

/// A pad provider that names South, draws it, and moves Submit to East.
struct LabelledPadProvider {
    inner: MockProvider,
    south: &'static str,
    glyph: AssetId,
}

impl InputProvider for LabelledPadProvider {
    fn poll(
        &mut self,
        events: &mut Vec<RawInputEvent>,
        text: &mut Vec<TextInputEvent>,
        controls: &mut ControlPathInterner,
    ) {
        self.inner.poll(events, text, controls);
    }
    fn devices(&self) -> &[InputDeviceDescription] {
        self.inner.devices()
    }
    fn display_name(&self, _device: InputDeviceId, control: &str) -> Option<Cow<'_, str>> {
        (control == "Gamepad/South").then_some(Cow::Borrowed(self.south))
    }
    fn glyph(&self, _device: InputDeviceId, control: &str) -> Option<AssetId> {
        (control == "Gamepad/South").then_some(self.glyph)
    }
    fn usage_control(&self, _device: InputDeviceId, usage: &str) -> Option<&str> {
        (usage == "Submit").then_some("Gamepad/East")
    }
    fn set_haptics(&mut self, _device: InputDeviceId, _low: f32, _high: f32, _duration: f32) {}
    fn stop_haptics(&mut self, _device: InputDeviceId) {}
}

#[test]
fn display_names_glyphs_and_usage_moves_come_from_the_owning_provider() {
    let mut registry = InputProviderRegistry::new();
    let glyphs = [AssetId::new(), AssetId::new()];
    for (id, south, glyph) in [
        (InputDeviceId(10), "Cross", glyphs[0]),
        (InputDeviceId(20), "A", glyphs[1]),
    ] {
        registry.add(Box::new(LabelledPadProvider {
            inner: MockProvider::with_devices(vec![InputDeviceDescription {
                id,
                layout: "Gamepad".into(),
                name: "Test pad".to_string(),
                platform_user: None,
                controls: Vec::new(),
            }]),
            south,
            glyph,
        }));
    }
    registry.add(Box::new(MockProvider::with_keyboard_and_mouse()));

    let name = |device, control| {
        registry
            .display_name(InputDeviceId(device), control)
            .map(Cow::into_owned)
    };
    assert_eq!(name(10, "Gamepad/South").as_deref(), Some("Cross"));
    assert_eq!(name(20, "Gamepad/South").as_deref(), Some("A"));
    assert_eq!(name(20, "Gamepad/East"), None);
    assert_eq!(name(0, "Keyboard/KeyW"), None, "the mock names nothing");
    assert_eq!(name(99, "Gamepad/South"), None, "no provider owns 99");
    assert_eq!(registry.glyph(InputDeviceId(20), "Gamepad/South"), Some(glyphs[1]));
    assert_eq!(registry.glyph(InputDeviceId(0), "Keyboard/KeyW"), None);
    assert_eq!(
        registry.usage_control(InputDeviceId(10), "Submit"),
        Some("Gamepad/East")
    );
    assert_eq!(registry.usage_control(InputDeviceId(0), "Submit"), None);
}

#[test]
fn replace_with_control_refresh_and_binding_panel_routing() {
    struct MutablePanelProvider {
        devices: Vec<InputDeviceDescription>,
        panel_opened: std::sync::Arc<std::sync::atomic::AtomicBool>,
        mutate_on_poll: bool,
    }
    impl InputProvider for MutablePanelProvider {
        fn poll(
            &mut self,
            _events: &mut Vec<RawInputEvent>,
            _text: &mut Vec<TextInputEvent>,
            _controls: &mut ControlPathInterner,
        ) {
            if self.mutate_on_poll {
                self.devices[0].controls[0].value_type = InputValueKind::Axis;
            }
        }
        fn devices(&self) -> &[InputDeviceDescription] {
            &self.devices
        }
        fn set_haptics(&mut self, _device_id: InputDeviceId, _low: f32, _high: f32, _duration_secs: f32) {}
        fn stop_haptics(&mut self, _device_id: InputDeviceId) {}
        fn binding_panel(&mut self, _user: InputUser, _devices: &[InputDeviceId]) -> Option<InputBindingPanel> {
            let flag = self.panel_opened.clone();
            Some(InputBindingPanel::new(move || {
                flag.store(true, std::sync::atomic::Ordering::SeqCst);
                true
            }))
        }
    }

    let mut registry = InputProviderRegistry::new();
    registry.add(Box::new(MockProvider::with_keyboard_and_mouse()));
    assert_eq!(registry.devices().len(), 2);
    assert!(registry.binding_panel(InputUser::default(), &[]).is_none());

    let opened = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    registry.replace_with(Box::new(MutablePanelProvider {
        devices: vec![InputDeviceDescription {
            id: InputDeviceId(77),
            layout: "Gamepad".into(),
            name: "Custom".to_owned(),
            platform_user: None,
            controls: vec![ControlInfo {
                name: "Trigger".into(),
                binding_kind: InputControlBindingKind::Axis,
                value_type: InputValueKind::Button,
            }],
        }],
        panel_opened: opened.clone(),
        mutate_on_poll: true,
    }));
    assert_eq!(registry.devices().len(), 1);
    assert_eq!(registry.devices()[0].id, InputDeviceId(77));

    let mut raw = Vec::new();
    let mut text = Vec::new();
    let mut interner = ControlPathInterner::default();
    registry.poll(&mut raw, &mut text, &mut interner);
    assert_eq!(registry.devices()[0].controls[0].value_type, InputValueKind::Axis);

    let panel = registry
        .binding_panel(InputUser::default(), &[])
        .expect("panel present");
    assert!(panel.open());
    assert!(opened.load(std::sync::atomic::Ordering::SeqCst));
}

#[test]
fn registry_forwards_motion_sensor_enable_and_picks_strongest_permission() {
    struct SensorProvider {
        permission: MotionSensorPermission,
        enabled: std::sync::Arc<std::sync::atomic::AtomicBool>,
    }

    impl InputProvider for SensorProvider {
        fn poll(&mut self, _: &mut Vec<RawInputEvent>, _: &mut Vec<TextInputEvent>, _: &mut ControlPathInterner) {}
        fn devices(&self) -> &[InputDeviceDescription] {
            &[]
        }
        fn set_haptics(&mut self, _: InputDeviceId, _: f32, _: f32, _: f32) {}
        fn stop_haptics(&mut self, _: InputDeviceId) {}
        fn set_motion_sensors_enabled(&mut self, enabled: bool) {
            self.enabled.store(enabled, std::sync::atomic::Ordering::SeqCst);
        }
        fn motion_sensor_permission(&self) -> Option<MotionSensorPermission> {
            Some(self.permission)
        }
    }

    let mut registry = InputProviderRegistry::new();
    registry.add(Box::new(MockProvider::new()));
    assert_eq!(registry.motion_sensor_permission(), None);

    let first = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let second = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    registry.add(Box::new(SensorProvider {
        permission: MotionSensorPermission::Denied,
        enabled: first.clone(),
    }));
    assert_eq!(
        registry.motion_sensor_permission(),
        Some(MotionSensorPermission::Denied)
    );
    registry.add(Box::new(SensorProvider {
        permission: MotionSensorPermission::Pending,
        enabled: second.clone(),
    }));
    assert_eq!(
        registry.motion_sensor_permission(),
        Some(MotionSensorPermission::Pending)
    );

    registry.set_motion_sensors_enabled(true);
    assert!(first.load(std::sync::atomic::Ordering::SeqCst));
    assert!(second.load(std::sync::atomic::Ordering::SeqCst));
    registry.set_motion_sensors_enabled(false);
    assert!(!first.load(std::sync::atomic::Ordering::SeqCst));
    assert!(!second.load(std::sync::atomic::Ordering::SeqCst));

    // Verify full precedence matrix: Granted > Pending > Undetermined > Denied,
    // independent of provider registration order and with None providers mixed in.
    let ordered = [
        MotionSensorPermission::Granted,
        MotionSensorPermission::Pending,
        MotionSensorPermission::Undetermined,
        MotionSensorPermission::Denied,
    ];
    for (rank_a, &perm_a) in ordered.iter().enumerate() {
        for (rank_b, &perm_b) in ordered.iter().enumerate() {
            let expected = if rank_a <= rank_b { perm_a } else { perm_b };
            for pair in [(perm_a, perm_b), (perm_b, perm_a)] {
                let mut reg = InputProviderRegistry::new();
                reg.add(Box::new(MockProvider::new()));
                reg.add(Box::new(SensorProvider {
                    permission: pair.0,
                    enabled: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
                }));
                reg.add(Box::new(MockProvider::new()));
                reg.add(Box::new(SensorProvider {
                    permission: pair.1,
                    enabled: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
                }));
                assert_eq!(
                    reg.motion_sensor_permission(),
                    Some(expected),
                    "pair {pair:?} should resolve to {expected:?}"
                );
            }
        }
    }
}

include!("platform_users.rs");
