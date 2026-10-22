use crate::control_path::{ControlId, ControlPathInterner, DeviceId};
use crate::raw::TextInputEvent;
use crate::types::{ActionValue, ActionValueType, ControlBindingKind, GamepadModel};
use acacia_ecs::Resource;
use std::borrow::Cow;

/// One control's new value. The control is interned in the interner the
/// provider was polled with, so an event carries no string.
#[derive(Clone)]
pub struct RawInputEvent {
    pub device_id: DeviceId,
    pub control: ControlId,
    pub value: ActionValue,
}

/// An event that names its control by path, for a provider that queues
/// events outside [`InputProvider::poll`] and interns them when polled.
#[derive(Clone)]
pub struct QueuedInputEvent {
    pub device_id: DeviceId,
    pub control_path: Cow<'static, str>,
    pub value: ActionValue,
}

impl QueuedInputEvent {
    /// The event with its path interned in `controls`.
    pub fn intern(self, controls: &mut ControlPathInterner) -> RawInputEvent {
        RawInputEvent {
            device_id: self.device_id,
            control: ControlId(controls.intern(&self.control_path)),
            value: self.value,
        }
    }
}

#[derive(Clone)]
pub struct ControlInfo {
    pub name: &'static str,
    pub binding_kind: ControlBindingKind,
    pub value_type: ActionValueType,
}

impl ControlInfo {
    pub fn new(name: &'static str, binding_kind: ControlBindingKind) -> Self {
        Self {
            name,
            binding_kind,
            value_type: ActionValueType::from_binding_kind(binding_kind),
        }
    }

    pub fn typed(
        name: &'static str,
        binding_kind: ControlBindingKind,
        value_type: ActionValueType,
    ) -> Self {
        Self {
            name,
            binding_kind,
            value_type,
        }
    }
}

/// A platform account that owns devices, such as a console user. Devices that
/// report the same platform user join the input user holding one of them.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct PlatformUserId(core::num::NonZeroU64);

impl PlatformUserId {
    /// Returns `None` for 0, which means "no platform user".
    pub fn new(value: u64) -> Option<Self> {
        core::num::NonZeroU64::new(value).map(Self)
    }

    /// The nonzero value the provider reported.
    pub fn value(self) -> u64 {
        self.0.get()
    }
}

#[derive(Clone)]
pub struct DeviceInfo {
    pub id: DeviceId,
    pub device_type: &'static str,
    pub name: String,
    pub platform_user: Option<PlatformUserId>,
    pub controls: Vec<ControlInfo>,
}

pub trait InputProvider: Send + Sync {
    /// Appends the events since the last poll. A provider interns each
    /// control's `Layout/control` path in `controls`; a path it has interned
    /// before costs no allocation.
    fn poll(
        &mut self,
        events: &mut Vec<RawInputEvent>,
        text_events: &mut Vec<TextInputEvent>,
        controls: &mut ControlPathInterner,
    );
    fn devices(&self) -> &[DeviceInfo];
    fn gamepad_model(&self, _device_id: DeviceId) -> GamepadModel {
        GamepadModel::Generic
    }
    fn set_haptics(&mut self, device_id: DeviceId, low: f32, high: f32, duration_secs: f32);
    fn stop_haptics(&mut self, device_id: DeviceId);
}

/// Input providers handed over by a platform backend before the input pipeline
/// runs. The action layer drains this; a backend never needs to know it exists.
#[derive(Default)]
pub struct PendingInputProviders(pub Vec<Box<dyn InputProvider>>);

impl Resource for PendingInputProviders {}

pub struct InputProviderRegistry {
    providers: Vec<Box<dyn InputProvider>>,
    devices: Vec<DeviceInfo>,
}

impl InputProviderRegistry {
    pub fn new() -> Self {
        Self {
            providers: Vec::new(),
            devices: Vec::new(),
        }
    }

    pub fn add(&mut self, provider: Box<dyn InputProvider>) {
        self.providers.push(provider);
        self.refresh_devices();
    }

    pub fn replace_with(&mut self, provider: Box<dyn InputProvider>) {
        self.providers.clear();
        self.providers.push(provider);
        self.refresh_devices();
    }

    pub fn clear(&mut self) {
        self.providers.clear();
        self.devices.clear();
    }

    fn refresh_devices(&mut self) -> bool {
        if devices_match_providers(&self.devices, &self.providers) {
            return false;
        }
        self.devices.clear();
        for provider in &self.providers {
            self.devices.extend(provider.devices().iter().cloned());
        }
        true
    }
}

fn devices_match_providers(cached: &[DeviceInfo], providers: &[Box<dyn InputProvider>]) -> bool {
    let mut cached = cached.iter();
    for provider in providers {
        for device in provider.devices() {
            let Some(actual) = cached.next() else {
                return false;
            };
            if !device_info_matches(actual, device) {
                return false;
            }
        }
    }
    cached.next().is_none()
}

fn device_info_matches(a: &DeviceInfo, b: &DeviceInfo) -> bool {
    a.id == b.id
        && a.device_type == b.device_type
        && a.name == b.name
        && a.platform_user == b.platform_user
        && a.controls.len() == b.controls.len()
        && a.controls
            .iter()
            .zip(&b.controls)
            .all(|(a, b)| control_info_matches(a, b))
}

fn control_info_matches(a: &ControlInfo, b: &ControlInfo) -> bool {
    a.name == b.name && a.binding_kind == b.binding_kind && a.value_type == b.value_type
}

impl Default for InputProviderRegistry {
    fn default() -> Self {
        Self::new()
    }
}

impl InputProvider for InputProviderRegistry {
    fn poll(
        &mut self,
        events: &mut Vec<RawInputEvent>,
        text_events: &mut Vec<TextInputEvent>,
        controls: &mut ControlPathInterner,
    ) {
        for provider in &mut self.providers {
            provider.poll(events, text_events, controls);
        }
        self.refresh_devices();
    }

    fn devices(&self) -> &[DeviceInfo] {
        &self.devices
    }

    fn gamepad_model(&self, device_id: DeviceId) -> GamepadModel {
        self.providers
            .iter()
            .find(|provider| {
                provider
                    .devices()
                    .iter()
                    .any(|device| device.id == device_id)
            })
            .map_or(GamepadModel::Generic, |provider| {
                provider.gamepad_model(device_id)
            })
    }

    fn set_haptics(&mut self, device_id: DeviceId, low: f32, high: f32, duration_secs: f32) {
        for provider in &mut self.providers {
            if provider
                .devices()
                .iter()
                .any(|device| device.id == device_id)
            {
                provider.set_haptics(device_id, low, high, duration_secs);
                return;
            }
        }
    }

    fn stop_haptics(&mut self, device_id: DeviceId) {
        for provider in &mut self.providers {
            if provider
                .devices()
                .iter()
                .any(|device| device.id == device_id)
            {
                provider.stop_haptics(device_id);
                return;
            }
        }
    }
}

pub struct NullProvider;

impl InputProvider for NullProvider {
    fn poll(
        &mut self,
        _events: &mut Vec<RawInputEvent>,
        _text_events: &mut Vec<TextInputEvent>,
        _controls: &mut ControlPathInterner,
    ) {
    }

    fn devices(&self) -> &[DeviceInfo] {
        &[]
    }

    fn set_haptics(&mut self, _device_id: DeviceId, _low: f32, _high: f32, _duration_secs: f32) {}

    fn stop_haptics(&mut self, _device_id: DeviceId) {}
}

pub struct MockProvider {
    queue: Vec<QueuedInputEvent>,
    text_queue: Vec<TextInputEvent>,
    devices: Vec<DeviceInfo>,
}

impl MockProvider {
    pub fn new() -> Self {
        Self {
            queue: Vec::new(),
            text_queue: Vec::new(),
            devices: Vec::new(),
        }
    }

    pub fn with_devices(devices: Vec<DeviceInfo>) -> Self {
        Self {
            queue: Vec::new(),
            text_queue: Vec::new(),
            devices,
        }
    }

    pub fn enqueue(&mut self, event: QueuedInputEvent) {
        self.queue.push(event);
    }

    pub fn enqueue_text(&mut self, event: TextInputEvent) {
        self.text_queue.push(event);
    }

    pub fn with_keyboard_and_mouse() -> Self {
        let keyboard = DeviceInfo {
            id: DeviceId(0),
            device_type: "Keyboard",
            name: "Keyboard".to_string(),
            platform_user: None,
            controls: vec![
                ControlInfo::new("Space", ControlBindingKind::Button),
                ControlInfo::new("Enter", ControlBindingKind::Button),
                ControlInfo::new("Escape", ControlBindingKind::Button),
                ControlInfo::new("KeyW", ControlBindingKind::Button),
                ControlInfo::new("KeyA", ControlBindingKind::Button),
                ControlInfo::new("KeyS", ControlBindingKind::Button),
                ControlInfo::new("KeyD", ControlBindingKind::Button),
            ],
        };

        let mouse = DeviceInfo {
            id: DeviceId(1),
            device_type: "Mouse",
            name: "Mouse".to_string(),
            platform_user: None,
            controls: vec![
                ControlInfo::new("LeftButton", ControlBindingKind::Button),
                ControlInfo::new("RightButton", ControlBindingKind::Button),
                ControlInfo::new("MiddleButton", ControlBindingKind::Button),
                ControlInfo::new("Delta", ControlBindingKind::Vector2),
                ControlInfo::new("ScrollDelta", ControlBindingKind::Vector2),
            ],
        };

        Self {
            queue: Vec::new(),
            text_queue: Vec::new(),
            devices: vec![keyboard, mouse],
        }
    }
}

impl Default for MockProvider {
    fn default() -> Self {
        Self::new()
    }
}

impl InputProvider for MockProvider {
    fn poll(
        &mut self,
        events: &mut Vec<RawInputEvent>,
        text_events: &mut Vec<TextInputEvent>,
        controls: &mut ControlPathInterner,
    ) {
        events.extend(self.queue.drain(..).map(|event| event.intern(controls)));
        text_events.append(&mut self.text_queue);
    }

    fn devices(&self) -> &[DeviceInfo] {
        &self.devices
    }

    fn set_haptics(&mut self, _device_id: DeviceId, _low: f32, _high: f32, _duration_secs: f32) {}

    fn stop_haptics(&mut self, _device_id: DeviceId) {}
}

#[cfg(test)]
#[path = "tests/provider/mod.rs"]
mod tests;
