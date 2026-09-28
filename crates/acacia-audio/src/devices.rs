//! Audio device enumeration.
//!
//! [`AudioDevices`] holds a snapshot of the input and output devices the host
//! reports. A native watcher enumerates on a separate thread, with platform
//! notifications waking it immediately on Apple/Windows/Android and an explicit polling
//! interval as fallback. The browser has
//! `devicechange` and needs no polling. Every change moves a generation, and
//! the plugin turns that into one `AudioNotice::DeviceListChanged` per change.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use acacia_ecs::{EventWriter, ResMut};

use crate::{AudioError, AudioNotice};

#[cfg(all(target_os = "android", not(test)))]
mod android;
mod change;
pub use change::{AudioDefaultDeviceChange, AudioDeviceListChange, AudioDeviceUpdate};

#[cfg(target_os = "ios")]
mod ios;

#[cfg(any(test, all(target_arch = "wasm32", target_os = "unknown")))]
mod browser;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
mod native;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
pub(crate) use native::find_device as find_native_device;
#[cfg(target_os = "windows")]
mod windows;
#[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
use native as platform;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
mod web;
#[cfg(all(target_arch = "wasm32", target_os = "unknown"))]
use web as platform;

/// The direction a device entry describes. Duplex hardware appears twice,
/// once per kind, under the same id.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum AudioDeviceKind {
    Input,
    Output,
}

/// One entry of the device list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioDeviceInfo {
    /// The host's identifier for the device: `host:device` on native hosts,
    /// the browser `deviceId` on the web. It is what the input and output
    /// options take to pick a device, and stays the same across reconnects
    /// where the platform allows.
    pub id: String,
    /// Human readable name. Browsers hide it until the page holds a
    /// microphone permission and a numbered placeholder stands in.
    pub name: String,
    pub kind: AudioDeviceKind,
    /// Whether the host routes streams of this kind here by default.
    pub is_default: bool,
    /// Channel count of the device's default configuration, when known.
    pub channels: Option<u16>,
    /// Sample rate of the device's default configuration, when known.
    pub sample_rate: Option<u32>,
}

/// The list shared between the watcher and the game.
#[derive(Default)]
pub(crate) struct DeviceCache {
    devices: Mutex<Arc<[AudioDeviceInfo]>>,
    generation: AtomicU64,
    requested: AtomicU64,
}

impl DeviceCache {
    /// Replace the list. Returns whether it differed from the stored one,
    /// in which case the generation moved.
    #[cfg(any(test, not(target_arch = "wasm32")))]
    pub(crate) fn store(&self, devices: Vec<AudioDeviceInfo>) -> bool {
        self.store_current(None, devices)
    }

    #[cfg(any(test, target_arch = "wasm32"))]
    fn begin_refresh(&self) -> u64 {
        let _stored = self.devices.lock().expect("audio device list");
        self.requested
            .fetch_add(1, Ordering::AcqRel)
            .wrapping_add(1)
    }

    fn store_current(&self, request: Option<u64>, devices: Vec<AudioDeviceInfo>) -> bool {
        let mut stored = self.devices.lock().expect("audio device list");
        if request.is_some_and(|request| request != self.requested.load(Ordering::Acquire)) {
            return false;
        }
        if stored.as_ref() == devices {
            return false;
        }
        *stored = devices.into();
        self.generation.fetch_add(1, Ordering::AcqRel);
        true
    }

    fn snapshot(&self) -> Vec<AudioDeviceInfo> {
        self.devices.lock().expect("audio device list").to_vec()
    }

    fn observation(&self) -> (u64, Arc<[AudioDeviceInfo]>) {
        let devices = self.devices.lock().expect("audio device list");
        (self.generation(), devices.clone())
    }

    fn generation(&self) -> u64 {
        self.generation.load(Ordering::Acquire)
    }
}

/// The input and output devices the host reports.
///
/// The list starts empty. [`refresh`](Self::refresh) fills it once and
/// [`watch`](Self::watch) keeps it current; both make
/// `AudioNotice::DeviceListChanged` fire for the first list and then for
/// every plug or unplug. Enumeration talks to the host, so on native
/// targets the watcher runs it on a thread of its own.
pub struct AudioDevices {
    cache: Arc<DeviceCache>,
    reported: u64,
    reported_devices: Arc<[AudioDeviceInfo]>,
    watcher: Option<platform::Watcher>,
}

impl acacia_ecs::Resource for AudioDevices {}

impl Default for AudioDevices {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioDevices {
    pub fn new() -> Self {
        Self {
            cache: Arc::new(DeviceCache::default()),
            reported: 0,
            reported_devices: Arc::default(),
            watcher: None,
        }
    }

    /// Ask the host for its devices now, without a resource. Native only:
    /// the browser answers asynchronously through [`refresh`](Self::refresh).
    #[cfg(not(all(target_arch = "wasm32", target_os = "unknown")))]
    pub fn enumerate() -> Result<Vec<AudioDeviceInfo>, AudioError> {
        native::enumerate()
    }

    /// Every known device in host order.
    pub fn list(&self) -> Vec<AudioDeviceInfo> {
        self.cache.snapshot()
    }

    pub fn inputs(&self) -> Vec<AudioDeviceInfo> {
        self.of_kind(AudioDeviceKind::Input)
    }

    pub fn outputs(&self) -> Vec<AudioDeviceInfo> {
        self.of_kind(AudioDeviceKind::Output)
    }

    pub fn default_input(&self) -> Option<AudioDeviceInfo> {
        self.inputs().into_iter().find(|device| device.is_default)
    }

    pub fn default_output(&self) -> Option<AudioDeviceInfo> {
        self.outputs().into_iter().find(|device| device.is_default)
    }

    /// The device of `kind` with this id, if the list has it.
    pub fn find(&self, kind: AudioDeviceKind, id: &str) -> Option<AudioDeviceInfo> {
        self.of_kind(kind)
            .into_iter()
            .find(|device| device.id == id)
    }

    /// Moves every time the list changes.
    pub fn generation(&self) -> u64 {
        self.cache.generation()
    }

    /// Ask the host for the list now. Native hosts answer before this
    /// returns; the browser answers asynchronously, and the generation moves
    /// once the list lands.
    pub fn refresh(&self) -> Result<(), AudioError> {
        platform::refresh(&self.cache)
    }

    /// Keep the list current. Apple/Windows/Android changes wake enumeration immediately;
    /// native hosts also poll every `interval` as a fallback, starting now,
    /// on a thread of their own. The browser listens for
    /// `devicechange` and ignores the interval. Calling it again restarts
    /// the watcher.
    pub fn watch(&mut self, interval: Duration) -> Result<(), AudioError> {
        self.watcher = None;
        self.watcher = Some(platform::Watcher::start(Arc::clone(&self.cache), interval)?);
        Ok(())
    }

    pub fn unwatch(&mut self) {
        self.watcher = None;
    }

    pub fn is_watching(&self) -> bool {
        self.watcher.is_some()
    }

    fn of_kind(&self, kind: AudioDeviceKind) -> Vec<AudioDeviceInfo> {
        let mut devices = self.list();
        devices.retain(|device| device.kind == kind);
        devices
    }

    /// Coalesce completed enumerations against the last reported observation.
    pub(crate) fn take_change(&mut self) -> Option<AudioDeviceListChange> {
        let (generation, current) = self.cache.observation();
        if generation == self.reported {
            return None;
        }
        let change = AudioDeviceListChange {
            previous_generation: self.reported,
            generation,
            previous: std::mem::replace(&mut self.reported_devices, current.clone()),
            current,
        };
        self.reported = generation;
        Some(change)
    }

    #[cfg(test)]
    pub(crate) fn cache(&self) -> &Arc<DeviceCache> {
        &self.cache
    }
}

/// Turn a changed device list into a notice, once per change.
pub(crate) fn audio_device_watch(
    devices: Option<ResMut<'_, AudioDevices>>,
    mut notices: EventWriter<'_, AudioNotice>,
) {
    if let Some(mut devices) = devices
        && let Some(change) = devices.take_change()
    {
        notices.send(AudioNotice::DeviceListChanged(change));
    }
}

#[cfg(test)]
#[path = "tests/devices/mod.rs"]
mod tests;
