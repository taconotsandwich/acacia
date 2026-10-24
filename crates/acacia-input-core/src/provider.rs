use crate::control_path::{ActionId, ControlId, ControlPathInterner, DeviceId, InputUser, MapId};
use crate::raw::TextInputEvent;
use crate::types::{ActionValue, ActionValueType, ControlBindingKind, GamepadModel};
use acacia_core::AssetId;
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

/// An owned panel operation. Prepare it while accessing input, then open it
/// after releasing that borrow so a platform callback may reenter the engine.
/// Operations stay on their originating thread and run at most once.
pub struct InputBindingPanel(Box<dyn FnOnce() -> bool>);

impl InputBindingPanel {
    pub fn new(open: impl FnOnce() -> bool + 'static) -> Self {
        Self(Box::new(open))
    }

    pub fn open(self) -> bool {
        (self.0)()
    }
}

/// How a device's controls become actions.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum InputResolution {
    /// The provider writes control values, and the user's bindings resolve
    /// them.
    #[default]
    Bindings,
    /// The provider resolves actions itself and writes them with
    /// [`InputProvider::poll_actions`]; bindings skip its devices.
    Actions,
}

/// An action value an action-mode provider resolved for a user. It holds
/// until the provider writes the action again.
#[derive(Clone)]
pub struct ProviderActionEvent {
    /// The provider's devices that supplied this value. The value expires
    /// when none remain connected and eligible for the user.
    pub devices: Vec<DeviceId>,
    pub user: InputUser,
    pub action: ActionId,
    pub value: ActionValue,
}

#[derive(Clone)]
pub struct ControlInfo {
    pub name: Cow<'static, str>,
    pub binding_kind: ControlBindingKind,
    pub value_type: ActionValueType,
}

impl ControlInfo {
    pub fn new(name: impl Into<Cow<'static, str>>, binding_kind: ControlBindingKind) -> Self {
        Self {
            name: name.into(),
            binding_kind,
            value_type: ActionValueType::from_binding_kind(binding_kind),
        }
    }

    pub fn typed(
        name: impl Into<Cow<'static, str>>,
        binding_kind: ControlBindingKind,
        value_type: ActionValueType,
    ) -> Self {
        Self {
            name: name.into(),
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

/// A device as its provider declares it: by the layout that names its
/// controls, which are the layout's controls.
#[derive(Clone)]
pub struct DeviceInfo {
    pub id: DeviceId,
    pub layout: Cow<'static, str>,
    pub name: String,
    pub platform_user: Option<PlatformUserId>,
    pub controls: Vec<ControlInfo>,
}

/// A source of devices and their control values. The built-in keyboard,
/// mouse, gamepad and touch providers use it as any other provider does.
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
    /// What the device prints on the control at `control`, a
    /// `Layout/control` path: "Cross" for `Gamepad/South` on a PlayStation
    /// pad. `None` shows the control's own name.
    fn display_name(&self, _device_id: DeviceId, _control: &str) -> Option<Cow<'_, str>> {
        None
    }
    /// The texture asset drawn for the control at `control`, when the
    /// provider has one.
    fn glyph(&self, _device_id: DeviceId, _control: &str) -> Option<AssetId> {
        None
    }
    /// The `Layout/control` path that fills `usage` on the device when the
    /// provider moved it off the control its layout gives it. `None` keeps
    /// the layout's.
    fn usage_control(&self, _device_id: DeviceId, _usage: &str) -> Option<&str> {
        None
    }
    /// Rumbles the device's motors; the registry calls only the provider
    /// that owns the device.
    fn set_haptics(&mut self, device_id: DeviceId, low: f32, high: f32, duration_secs: f32);
    fn stop_haptics(&mut self, device_id: DeviceId);
    /// How the device's controls become actions. A device in action mode
    /// gives its user the actions [`Self::poll_actions`] writes, and the
    /// user's bindings skip it.
    fn resolution(&self, _device_id: DeviceId) -> InputResolution {
        InputResolution::Bindings
    }
    /// Appends the action values resolved since the last poll. Called after
    /// [`Self::poll`].
    fn poll_actions(&mut self, _actions: &mut Vec<ProviderActionEvent>) {}
    /// The user's active maps, highest priority first, or the devices it
    /// reads, changed. Every provider hears it; one in action mode turns on
    /// the matching action sets on those of the devices it owns.
    fn active_maps_changed(&mut self, _user: InputUser, _devices: &[DeviceId], _maps: &[MapId]) {}
    /// Prepares the provider's panel for a user who reads `devices`.
    /// The owned operation must not borrow the provider or input resource.
    fn binding_panel(
        &mut self,
        _user: InputUser,
        _devices: &[DeviceId],
    ) -> Option<InputBindingPanel> {
        None
    }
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

    /// Removes the provider that owns `device`, including all its devices.
    pub fn remove(&mut self, device: DeviceId) -> bool {
        let Some(index) = self
            .providers
            .iter()
            .position(|provider| owns(provider.as_ref(), device))
        else {
            return false;
        };
        self.providers.remove(index);
        self.refresh_devices();
        true
    }

    pub fn clear(&mut self) {
        self.providers.clear();
        self.devices.clear();
    }

    fn owner(&self, device_id: DeviceId) -> Option<&dyn InputProvider> {
        self.providers
            .iter()
            .find(|provider| owns(provider.as_ref(), device_id))
            .map(|provider| provider.as_ref())
    }

    fn owner_mut(&mut self, device_id: DeviceId) -> Option<&mut Box<dyn InputProvider>> {
        self.providers
            .iter_mut()
            .find(|provider| owns(provider.as_ref(), device_id))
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

fn owns(provider: &dyn InputProvider, device_id: DeviceId) -> bool {
    provider
        .devices()
        .iter()
        .any(|device| device.id == device_id)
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
        && a.layout == b.layout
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
        self.owner(device_id)
            .map_or(GamepadModel::Generic, |provider| {
                provider.gamepad_model(device_id)
            })
    }

    fn display_name(&self, device_id: DeviceId, control: &str) -> Option<Cow<'_, str>> {
        self.owner(device_id)?.display_name(device_id, control)
    }

    fn glyph(&self, device_id: DeviceId, control: &str) -> Option<AssetId> {
        self.owner(device_id)?.glyph(device_id, control)
    }

    fn usage_control(&self, device_id: DeviceId, usage: &str) -> Option<&str> {
        self.owner(device_id)?.usage_control(device_id, usage)
    }

    fn set_haptics(&mut self, device_id: DeviceId, low: f32, high: f32, duration_secs: f32) {
        if let Some(provider) = self.owner_mut(device_id) {
            provider.set_haptics(device_id, low, high, duration_secs);
        }
    }

    fn stop_haptics(&mut self, device_id: DeviceId) {
        if let Some(provider) = self.owner_mut(device_id) {
            provider.stop_haptics(device_id);
        }
    }

    fn resolution(&self, device_id: DeviceId) -> InputResolution {
        self.owner(device_id)
            .map_or(InputResolution::Bindings, |provider| {
                provider.resolution(device_id)
            })
    }

    fn poll_actions(&mut self, actions: &mut Vec<ProviderActionEvent>) {
        for provider in &mut self.providers {
            provider.poll_actions(actions);
        }
    }

    fn active_maps_changed(&mut self, user: InputUser, devices: &[DeviceId], maps: &[MapId]) {
        for provider in &mut self.providers {
            provider.active_maps_changed(user, devices, maps);
        }
    }

    fn binding_panel(
        &mut self,
        user: InputUser,
        devices: &[DeviceId],
    ) -> Option<InputBindingPanel> {
        let panels = self
            .providers
            .iter_mut()
            .filter_map(|provider| provider.binding_panel(user, devices))
            .collect::<Vec<_>>();
        (!panels.is_empty()).then(|| {
            InputBindingPanel::new(move || panels.into_iter().any(InputBindingPanel::open))
        })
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
            layout: "Keyboard".into(),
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
            layout: "Mouse".into(),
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
