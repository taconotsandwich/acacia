use acacia_audio_mixer::backend::AudioBackendInternal;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::JoinHandle;
use std::time::Duration;

use cpal::SupportedStreamConfig;
use cpal::traits::{DeviceTrait, HostTrait};

use super::{AudioDeviceInfo, AudioDeviceKind, DeviceCache};
use acacia_audio_core::AudioError;

/// Failure when locating a native CPAL audio device.
#[derive(Debug, thiserror::Error)]
pub enum DeviceLookupError {
    #[error("{} device {device:?}: {source}", device_label(*.kind))]
    InvalidDeviceId {
        kind: AudioDeviceKind,
        device: String,
        #[source]
        source: cpal::Error,
    },
    #[error("no default audio {} device found", device_label(*.0))]
    NoDefaultDevice(AudioDeviceKind),
    #[error("{} device {device:?} is not present", device_label(*.kind))]
    NotFound { kind: AudioDeviceKind, device: String },
}

fn device_label(kind: AudioDeviceKind) -> &'static str {
    match kind {
        AudioDeviceKind::Input => "input",
        AudioDeviceKind::Output => "output",
    }
}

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
    pub backend: acacia_audio_mixer::backend::AudioBackend,
    pub devices: Vec<DeviceProbe>,
    pub default_input: Option<String>,
    pub default_output: Option<String>,
}

impl HostProbe {
    pub(super) fn include_default(&mut self, kind: AudioDeviceKind, mut device: DeviceProbe) {
        let default = match kind {
            AudioDeviceKind::Input => {
                device.output = None;
                &mut self.default_input
            }
            AudioDeviceKind::Output => {
                device.input = None;
                &mut self.default_output
            }
        };
        *default = Some(device.id.clone());
        if let Some(existing) = self.devices.iter_mut().find(|entry| entry.id == device.id) {
            existing.input = existing.input.or(device.input);
            existing.output = existing.output.or(device.output);
        } else {
            // Android (and some ALSA configurations) supplies a logical default
            // handle that is absent from its physical-device enumeration.
            self.devices.push(device);
        }
    }
}
/// One entry per direction a device supports, flagged as default by id.
pub(super) fn entries(probe: HostProbe) -> Vec<AudioDeviceInfo> {
    let mut list = Vec::with_capacity(probe.devices.len());
    for device in probe.devices {
        let entry = |kind, direction: Direction, default: &Option<String>| AudioDeviceInfo {
            backend: probe.backend,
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
            list.push(entry(AudioDeviceKind::Output, output, &probe.default_output));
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

fn probe_host(host: cpal::Host) -> Result<HostProbe, AudioError> {
    let default_input = host.default_input_device().and_then(probe_device);
    let default_output = host.default_output_device().and_then(probe_device);
    let devices = host
        .devices()
        .map_err(|error| AudioError::Device(error.to_string()))?
        .filter_map(probe_device)
        .collect();
    let mut probe = HostProbe {
        backend: acacia_audio_mixer::backend::AudioBackend::from_host(host.id())?,
        devices,
        default_input: None,
        default_output: None,
    };
    if let Some(device) = default_input {
        probe.include_default(AudioDeviceKind::Input, device);
    }
    if let Some(device) = default_output {
        probe.include_default(AudioDeviceKind::Output, device);
    }
    Ok(probe)
}

fn probe_device(device: cpal::Device) -> Option<DeviceProbe> {
    // A device unplugged during the walk has no id; the next refresh drops it.
    let id = device.id().ok()?;
    let name = device
        .description()
        .map_or_else(|_| device.to_string(), |description| description.name().to_owned());
    Some(DeviceProbe {
        id: acacia_audio_mixer::backend::device_id::format(&id),
        name,
        input: device
            .supports_input()
            .then(|| direction(device.default_input_config())),
        output: device
            .supports_output()
            .then(|| direction(device.default_output_config())),
    })
}
pub fn find_device(
    host: &cpal::Host,
    kind: AudioDeviceKind,
    requested: Option<&str>,
) -> Result<cpal::Device, DeviceLookupError> {
    let parsed = requested
        .map(|id| {
            acacia_audio_mixer::backend::device_id::parse(id).map_err(|source| DeviceLookupError::InvalidDeviceId {
                kind,
                device: id.to_owned(),
                source,
            })
        })
        .transpose()?;
    let default = match kind {
        AudioDeviceKind::Input => host.default_input_device(),
        AudioDeviceKind::Output => host.default_output_device(),
    };
    let Some(parsed) = parsed else {
        return default.ok_or(DeviceLookupError::NoDefaultDevice(kind));
    };
    if let Some(default) = default
        && default.id().is_ok_and(|id| id == parsed)
    {
        return Ok(default);
    }
    host.device_by_id(&parsed).ok_or_else(|| DeviceLookupError::NotFound {
        kind,
        device: requested.unwrap().to_owned(),
    })
}

pub(super) fn enumerate() -> Result<Vec<AudioDeviceInfo>, AudioError> {
    discover(&[])
}

fn discover(previous: &[AudioDeviceInfo]) -> Result<Vec<AudioDeviceInfo>, AudioError> {
    let default = cpal::default_host().id();
    let mut hosts = cpal::ALL_HOSTS.to_vec();
    hosts.sort_by_key(|id| *id != default);
    #[allow(unused_mut)]
    let mut probes = hosts
        .into_iter()
        // cpal also lists hosts that no backend of this build stands for.
        .filter_map(|id| acacia_audio_mixer::backend::AudioBackend::from_host(id).ok())
        .map(|backend| {
            let probe = acacia_audio_mixer::backend::host_for(Some(backend), None)
                .map_err(|error| AudioError::Device(error.to_string()))
                .and_then(probe_host);
            (backend, probe)
        })
        .collect::<Vec<_>>();
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    if crate::output::phase::available() {
        // PHASE has a system route, not independently selectable HAL devices.
        // Its stream's PCM format is selected when opening the pull node.
        probes.push((
            acacia_audio_mixer::backend::AudioBackend::Phase,
            Ok(HostProbe {
                backend: acacia_audio_mixer::backend::AudioBackend::Phase,
                devices: vec![DeviceProbe {
                    id: crate::output::phase::DEVICE_ID.into(),
                    name: crate::output::phase::DEVICE_NAME.into(),
                    input: None,
                    output: Some(Direction {
                        channels: None,
                        sample_rate: None,
                    }),
                }],
                default_input: None,
                default_output: Some(crate::output::phase::DEVICE_ID.into()),
            }),
        ));
    }
    merge_probes(probes, previous)
}

pub(super) fn merge_probes(
    probes: Vec<(acacia_audio_mixer::backend::AudioBackend, Result<HostProbe, AudioError>)>,
    previous: &[AudioDeviceInfo],
) -> Result<Vec<AudioDeviceInfo>, AudioError> {
    let mut devices = Vec::new();
    let mut refreshed = false;
    let mut errors = Vec::new();
    for (backend, probe) in probes {
        match probe {
            Ok(probe) => {
                refreshed = true;
                devices.extend(entries(probe));
            }
            Err(error) => {
                errors.push(format!("{}: {error}", backend.id()));
                devices.extend(previous.iter().filter(|device| device.backend == backend).cloned());
            }
        }
    }
    if refreshed {
        Ok(devices)
    } else {
        Err(AudioError::Device(errors.join("; ")))
    }
}

pub(super) fn refresh(cache: &Arc<DeviceCache>) -> Result<(), AudioError> {
    cache.store(discover(&cache.snapshot())?);
    Ok(())
}

/// Run the native watcher thread body: refresh once, then park indefinitely
/// when OS notifications are active or wait `fallback_interval` otherwise.
pub(super) fn run_watcher_loop(
    stopping: &AtomicBool,
    fallback_interval: Duration,
    mut is_covered: impl FnMut() -> bool,
    mut refresh_once: impl FnMut(),
) {
    while !stopping.load(Ordering::Acquire) {
        refresh_once();
        if stopping.load(Ordering::Acquire) {
            break;
        }
        if is_covered() {
            std::thread::park();
        } else {
            std::thread::park_timeout(fallback_interval);
        }
    }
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
                #[cfg(target_os = "ios")]
                let notifications = super::ios::Notifications::new(std::thread::current())
                    .map_err(|error| eprintln!("{error}; using device polling"))
                    .ok();
                #[cfg(all(target_os = "android", not(test)))]
                let notifications = super::android::Notifications::new(std::thread::current())
                    .map_err(|error| eprintln!("{error}; using device polling"))
                    .ok();
                #[cfg(target_os = "macos")]
                let notifications = super::macos::Notifications::new(std::thread::current())
                    .map_err(|error| eprintln!("{error}; using device polling"))
                    .ok();
                #[cfg(target_os = "windows")]
                let notifications = super::windows::Notifications::new(std::thread::current())
                    .map_err(|error| eprintln!("{error}; using device polling"))
                    .ok();
                #[cfg(target_os = "linux")]
                let notifications = super::linux::Notifications::new(std::thread::current())
                    .map_err(|error| eprintln!("{error}; using device polling"))
                    .ok();
                #[cfg(not(any(
                    target_os = "ios",
                    all(target_os = "android", not(test)),
                    target_os = "macos",
                    target_os = "windows",
                    target_os = "linux",
                )))]
                let notifications: Option<()> = None;
                #[cfg(target_os = "linux")]
                let is_covered = || {
                    notifications
                        .as_ref()
                        .is_some_and(super::linux::Notifications::poll_coverage)
                };
                #[cfg(not(target_os = "linux"))]
                let is_covered = || notifications.is_some();
                run_watcher_loop(&stopping, interval, is_covered, || {
                    // A host that fails to answer keeps the last good list.
                    let _ = refresh(&cache);
                });
                drop(notifications);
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
