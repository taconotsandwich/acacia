use super::provider_session::{PanelLease, Session, SharedSession};
use acacia_core::AssetId;
use acacia_input::provider::{DeviceInfo, InputProvider, RawInputEvent};
use acacia_input::raw::TextInputEvent;
use acacia_input::{ControlPathInterner, DeviceId};
use acacia_scripting_core::FfiInputProviderRumble;
use std::borrow::Cow;
use std::collections::{HashMap, VecDeque};
use std::sync::{Arc, Mutex, MutexGuard};

pub(super) type Shared = Arc<Mutex<Stream>>;

#[derive(Default)]
pub(super) struct Providers {
    pub contexts: HashMap<u64, Session>,
}
impl acacia_ecs::Resource for Providers {}

#[derive(Clone, Default)]
pub(super) struct Metadata {
    pub labels: HashMap<String, String>,
    pub glyphs: HashMap<String, AssetId>,
    pub usages: HashMap<String, String>,
}

#[derive(Default)]
pub(super) struct Stream {
    pub events: Vec<RawInputEvent>,
    pub metadata: Metadata,
    pub dirty: bool,
    pub rumbles: VecDeque<FfiInputProviderRumble>,
}

pub(super) fn lock<T>(shared: &Arc<Mutex<T>>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(|error| error.into_inner())
}

pub(super) struct ManagedDevice {
    pub devices: Vec<DeviceInfo>,
    pub stream: Shared,
    pub metadata: Metadata,
    pub session: SharedSession,
    pub context: u64,
}

impl InputProvider for ManagedDevice {
    fn poll(
        &mut self,
        events: &mut Vec<RawInputEvent>,
        _text: &mut Vec<TextInputEvent>,
        _controls: &mut ControlPathInterner,
    ) {
        let mut stream = lock(&self.stream);
        events.append(&mut stream.events);
        if stream.dirty {
            self.metadata.clone_from(&stream.metadata);
            stream.dirty = false;
        }
    }
    fn resolution(&self, _device: DeviceId) -> acacia_input::InputResolution {
        lock(&self.session).resolution
    }
    fn poll_actions(&mut self, events: &mut Vec<acacia_input::ProviderActionEvent>) {
        events.append(&mut lock(&self.session).actions);
    }
    fn active_maps_changed(
        &mut self,
        user: acacia_input::InputUser,
        devices: &[DeviceId],
        maps: &[acacia_input::MapId],
    ) {
        let mut session = lock(&self.session);
        if session
            .reported
            .get(&user)
            .is_some_and(|(old_devices, old_maps)| old_devices == devices && old_maps == maps)
        {
            return;
        }
        if devices.is_empty() && maps.is_empty() {
            if session.reported.remove(&user).is_none() {
                return;
            }
        } else {
            session
                .reported
                .insert(user, (devices.to_vec(), maps.to_vec()));
        }
        session.maps.push_back((user, maps.to_vec()));
    }
    fn binding_panel(
        &mut self,
        user: acacia_input::InputUser,
        devices: &[DeviceId],
    ) -> Option<acacia_input::provider::InputBindingPanel> {
        if !devices
            .iter()
            .any(|device| self.devices.iter().any(|info| info.id == *device))
        {
            return None;
        }
        let mut session = lock(&self.session);
        let callback = session.panel?;
        if session.closed || session.panel_prepared {
            return None;
        }
        session.panel_prepared = true;
        drop(session);
        let lease = PanelLease(self.session.clone());
        let context = self.context;
        Some(acacia_input::provider::InputBindingPanel::new(move || {
            let lease = lease;
            if lock(&lease.0).closed {
                return false;
            }
            // SAFETY: `acacia_input_provider_create` requires the callback to
            // stay callable with any arguments until this context closes, and
            // the check above saw it open. The context closes before managed
            // code unloads. No world or mutex borrow crosses the callback,
            // which may end that same context.
            unsafe {
                callback(
                    context,
                    user.index()
                        .and_then(|index| i32::try_from(index).ok())
                        .unwrap_or(-1),
                ) != 0
            }
        }))
    }
    fn devices(&self) -> &[DeviceInfo] {
        &self.devices
    }
    fn display_name(&self, _device: DeviceId, control: &str) -> Option<Cow<'_, str>> {
        self.metadata
            .labels
            .get(control)
            .map(|label| Cow::Borrowed(label.as_str()))
    }
    fn glyph(&self, _device: DeviceId, control: &str) -> Option<AssetId> {
        self.metadata.glyphs.get(control).copied()
    }
    fn usage_control(&self, _device: DeviceId, usage: &str) -> Option<&str> {
        self.metadata.usages.get(usage).map(String::as_str)
    }
    fn set_haptics(&mut self, device: DeviceId, low: f32, high: f32, duration_secs: f32) {
        lock(&self.stream)
            .rumbles
            .push_back(FfiInputProviderRumble {
                device_id: device.0,
                low,
                high,
                duration: duration_secs as f64,
            });
    }
    fn stop_haptics(&mut self, device: DeviceId) {
        self.set_haptics(device, 0.0, 0.0, 0.0);
    }
}
