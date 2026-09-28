use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use cpal::SupportedStreamConfig;
use cpal::traits::{DeviceTrait, HostTrait};

use super::{AudioDeviceInfo, AudioDeviceKind, DeviceCache};
use crate::AudioError;

/// The default configuration of one direction of a device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct Direction {
    pub channels: Option<u16>,
    pub sample_rate: Option<u32>,
}

/// What one host device reports before it becomes list entries.
#[derive(Debug)]
pub(super) struct DeviceProbe {
    pub id: String,
    pub name: String,
    /// Present when the device captures.
    pub input: Option<Direction>,
    /// Present when the device plays.
    pub output: Option<Direction>,
}

#[derive(Debug)]
pub(super) struct HostProbe {
    pub devices: Vec<DeviceProbe>,
    pub default_input: Option<String>,
    pub default_output: Option<String>,
}

/// One entry per direction a device supports, flagged as default by id.
pub(super) fn entries(probe: HostProbe) -> Vec<AudioDeviceInfo> {
    let mut list = Vec::with_capacity(probe.devices.len());
    for device in probe.devices {
        let entry = |kind, direction: Direction, default: &Option<String>| AudioDeviceInfo {
            id: device.id.clone(),
            name: device.name.clone(),
            kind,
            is_default: default.as_deref() == Some(device.id.as_str()),
            channels: direction.channels,
            sample_rate: direction.sample_rate,
        };
        if let Some(input) = device.input {
            list.push(entry(AudioDeviceKind::Input, input, &probe.default_input));
        }
        if let Some(output) = device.output {
            list.push(entry(
                AudioDeviceKind::Output,
                output,
                &probe.default_output,
            ));
        }
    }
    list
}

fn direction(config: Result<SupportedStreamConfig, cpal::Error>) -> Direction {
    let config = config.ok();
    Direction {
        channels: config.as_ref().map(SupportedStreamConfig::channels),
        sample_rate: config.as_ref().map(SupportedStreamConfig::sample_rate),
    }
}

fn probe_host() -> Result<HostProbe, AudioError> {
    let host = cpal::default_host();
    let default_id = |device: Option<cpal::Device>| {
        device
            .and_then(|device| device.id().ok())
            .map(|id| id.to_string())
    };
    let default_input = default_id(host.default_input_device());
    let default_output = default_id(host.default_output_device());
    let mut devices = Vec::new();
    for device in host
        .devices()
        .map_err(|error| AudioError::Device(error.to_string()))?
    {
        // A device unplugged during the walk has no id; the next poll drops it.
        let Ok(id) = device.id() else {
            continue;
        };
        let name = device.description().map_or_else(
            |_| device.to_string(),
            |description| description.name().to_owned(),
        );
        devices.push(DeviceProbe {
            id: id.to_string(),
            name,
            input: device
                .supports_input()
                .then(|| direction(device.default_input_config())),
            output: device
                .supports_output()
                .then(|| direction(device.default_output_config())),
        });
    }
    Ok(HostProbe {
        devices,
        default_input,
        default_output,
    })
}

pub(super) fn enumerate() -> Result<Vec<AudioDeviceInfo>, AudioError> {
    probe_host().map(entries)
}

pub(super) fn refresh(cache: &Arc<DeviceCache>) -> Result<(), AudioError> {
    cache.store(enumerate()?);
    Ok(())
}

/// A thread that responds to native notifications and polls as a fallback.
pub(super) struct Watcher {
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl Watcher {
    pub(super) fn start(cache: Arc<DeviceCache>, interval: Duration) -> Result<Self, AudioError> {
        if interval.is_zero() {
            return Err(AudioError::InvalidParameter {
                name: "interval",
                reason: "must be longer than zero",
            });
        }
        let stop = Arc::new(AtomicBool::new(false));
        let stopping = Arc::clone(&stop);
        let thread = std::thread::Builder::new()
            .name("acacia-audio-devices".into())
            .spawn(move || {
                #[cfg(target_os = "android")]
                let _notifications = super::android::Notifications::new(std::thread::current())
                    .map_err(|error| eprintln!("{error}; using device polling"))
                    .ok();
                #[cfg(target_os = "macos")]
                let _notifications = super::macos::Notifications::new(std::thread::current())
                    .map_err(|error| eprintln!("{error}; using device polling"))
                    .ok();
                #[cfg(target_os = "windows")]
                let _notifications = super::windows::Notifications::new(std::thread::current())
                    .map_err(|error| eprintln!("{error}; using device polling"))
                    .ok();
                while !stopping.load(Ordering::Acquire) {
                    // A host that fails to answer keeps the last good list.
                    if let Ok(devices) = enumerate() {
                        cache.store(devices);
                    }
                    std::thread::park_timeout(interval);
                }
            })
            .map_err(|error| AudioError::Device(error.to_string()))?;
        Ok(Self {
            stop,
            thread: Some(thread),
        })
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        if let Some(thread) = self.thread.take() {
            thread.thread().unpark();
            let _ = thread.join();
        }
    }
}
