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
    Start(DeviceId, f32, f32, f32),
    Stop(DeviceId),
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
    fn devices(&self) -> &[DeviceInfo] {
        self.inner.devices()
    }
    fn set_haptics(&mut self, device: DeviceId, low: f32, high: f32, duration: f32) {
        self.calls
            .lock()
            .unwrap()
            .push(HapticsCall::Start(device, low, high, duration));
    }
    fn stop_haptics(&mut self, device: DeviceId) {
        self.calls.lock().unwrap().push(HapticsCall::Stop(device));
    }
}

#[test]
fn haptics_are_routed_only_to_the_provider_that_owns_the_pad() {
    let mut registry = InputProviderRegistry::new();
    let first = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    let second = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
    for (id, calls) in [
        (DeviceId(10), first.clone()),
        (DeviceId(20), second.clone()),
    ] {
        registry.add(Box::new(RumbleProvider {
            inner: MockProvider::with_devices(vec![DeviceInfo {
                id,
                device_type: "Gamepad",
                name: "Test pad".to_string(),
                platform_user: None,
                controls: Vec::new(),
            }]),
            calls,
        }));
    }
    registry.set_haptics(DeviceId(20), 0.25, 0.75, 0.5);
    registry.stop_haptics(DeviceId(20));
    registry.set_haptics(DeviceId(99), 1.0, 1.0, 1.0);
    registry.stop_haptics(DeviceId(99));
    assert!(first.lock().unwrap().is_empty());
    assert_eq!(
        *second.lock().unwrap(),
        [
            HapticsCall::Start(DeviceId(20), 0.25, 0.75, 0.5),
            HapticsCall::Stop(DeviceId(20))
        ]
    );
}

include!("platform_users.rs");
