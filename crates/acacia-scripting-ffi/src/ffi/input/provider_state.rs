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
    pub contexts: HashMap<u64, HashMap<u32, Shared>>,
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

pub(super) fn lock(shared: &Shared) -> MutexGuard<'_, Stream> {
    shared.lock().unwrap_or_else(|error| error.into_inner())
}

pub(super) struct ManagedDevice {
    pub devices: Vec<DeviceInfo>,
    pub stream: Shared,
    pub metadata: Metadata,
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
