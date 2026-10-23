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
                layout: "Gamepad".into(),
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
    fn devices(&self) -> &[DeviceInfo] {
        self.inner.devices()
    }
    fn display_name(&self, _device: DeviceId, control: &str) -> Option<Cow<'_, str>> {
        (control == "Gamepad/South").then_some(Cow::Borrowed(self.south))
    }
    fn glyph(&self, _device: DeviceId, control: &str) -> Option<AssetId> {
        (control == "Gamepad/South").then_some(self.glyph)
    }
    fn usage_control(&self, _device: DeviceId, usage: &str) -> Option<&str> {
        (usage == "Submit").then_some("Gamepad/East")
    }
    fn set_haptics(&mut self, _device: DeviceId, _low: f32, _high: f32, _duration: f32) {}
    fn stop_haptics(&mut self, _device: DeviceId) {}
}

#[test]
fn display_names_glyphs_and_usage_moves_come_from_the_owning_provider() {
    let mut registry = InputProviderRegistry::new();
    let glyphs = [AssetId::new(), AssetId::new()];
    for (id, south, glyph) in [
        (DeviceId(10), "Cross", glyphs[0]),
        (DeviceId(20), "A", glyphs[1]),
    ] {
        registry.add(Box::new(LabelledPadProvider {
            inner: MockProvider::with_devices(vec![DeviceInfo {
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
            .display_name(DeviceId(device), control)
            .map(Cow::into_owned)
    };
    assert_eq!(name(10, "Gamepad/South").as_deref(), Some("Cross"));
    assert_eq!(name(20, "Gamepad/South").as_deref(), Some("A"));
    assert_eq!(name(20, "Gamepad/East"), None);
    assert_eq!(name(0, "Keyboard/KeyW"), None, "the mock names nothing");
    assert_eq!(name(99, "Gamepad/South"), None, "no provider owns 99");
    assert_eq!(
        registry.glyph(DeviceId(20), "Gamepad/South"),
        Some(glyphs[1])
    );
    assert_eq!(registry.glyph(DeviceId(0), "Keyboard/KeyW"), None);
    assert_eq!(
        registry.usage_control(DeviceId(10), "Submit"),
        Some("Gamepad/East")
    );
    assert_eq!(registry.usage_control(DeviceId(0), "Submit"), None);
}

include!("platform_users.rs");
