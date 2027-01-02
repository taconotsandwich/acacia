//! What the platform side and the editor need of the mixer's script types. Games
//! cannot name this module.

use acacia_audio_core::AudioError;
use acacia_audio_core::engine::Validate;
use acacia_binary::Value;

use crate::backend::{AudioBackend, AudioBackendInfo};
use crate::event::snapshot::AudioSnapshot;

/// Decode the binary value form and validate it.
pub fn snapshot_from_value(value: Value) -> Result<AudioSnapshot, AudioError> {
    let snapshot: AudioSnapshot =
        acacia_binary::from_value(value).map_err(|error| AudioError::InvalidEvent(error.to_string()))?;
    snapshot.validate()?;
    Ok(snapshot)
}

/// The id that prefixes the device ids of a backend.
pub const fn backend_id(backend: AudioBackend) -> &'static str {
    match backend {
        AudioBackend::CoreAudio => "coreaudio",
        AudioBackend::Wasapi => "wasapi",
        AudioBackend::Alsa => "alsa",
        AudioBackend::AAudio => "aaudio",
        AudioBackend::WebAudio => "webaudio",
        AudioBackend::Asio => "asio",
        AudioBackend::Jack => "jack",
        AudioBackend::PipeWire => "pipewire",
        AudioBackend::PulseAudio => "pulseaudio",
        AudioBackend::Phase => "phase",
    }
}

/// Every backend, with what this build and host offer of it.
pub fn audio_backends() -> Vec<AudioBackendInfo> {
    AudioBackend::enumerate()
}

/// The backend whose id prefixes `id`.
pub fn backend_from_device_id(id: &str) -> Option<AudioBackend> {
    let (backend, device) = id.split_once(':')?;
    if device.is_empty() {
        return None;
    }
    AudioBackend::ALL
        .iter()
        .copied()
        .find(|value| backend_id(*value) == backend)
}

/// The cpal host behind this backend, if the build has one. ASIO runs on
/// a host of ours, which cpal only knows as its custom host.
pub fn backend_host_id(backend: AudioBackend) -> Option<cpal::HostId> {
    #[cfg(all(target_os = "windows", feature = "asio"))]
    if backend == AudioBackend::Asio {
        return Some(cpal::HostId::Custom);
    }
    cpal::ALL_HOSTS
        .iter()
        .copied()
        .find(|id| id.name().eq_ignore_ascii_case(backend_id(backend)))
}
