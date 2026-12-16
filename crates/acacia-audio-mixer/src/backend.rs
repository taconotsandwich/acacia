use std::fmt;

use acacia_audio_core::AudioError;

/// Failure when resolving or validating an audio backend or host.
#[derive(Debug)]
pub enum AudioBackendError {
    InvalidDevice(AudioError),
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    PhaseOutputOnly,
    #[cfg(not(target_arch = "wasm32"))]
    InvalidDeviceId {
        device: String,
        source: cpal::Error,
    },
    NotCompiled(AudioBackend),
    #[cfg(not(target_arch = "wasm32"))]
    HostUnavailable(cpal::Error),
    UnknownBackend(String),
}

impl From<AudioError> for AudioBackendError {
    fn from(error: AudioError) -> Self {
        Self::InvalidDevice(error)
    }
}

impl fmt::Display for AudioBackendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidDevice(error) => write!(f, "{error}"),
            #[cfg(any(target_os = "macos", target_os = "ios"))]
            Self::PhaseOutputOnly => {
                write!(
                    f,
                    "PHASE provides output only; select an input-capable backend for capture"
                )
            }
            #[cfg(not(target_arch = "wasm32"))]
            Self::InvalidDeviceId { device, source } => write!(f, "audio device {device:?}: {source}"),
            Self::NotCompiled(backend) => {
                write!(f, "audio backend {} is not compiled for this target", backend.id())
            }
            #[cfg(not(target_arch = "wasm32"))]
            Self::HostUnavailable(error) => write!(f, "{error}"),
            Self::UnknownBackend(id) => write!(f, "'{id}' is not an audio backend."),
        }
    }
}

impl std::error::Error for AudioBackendError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidDevice(error) => Some(error),
            #[cfg(not(target_arch = "wasm32"))]
            Self::InvalidDeviceId { source, .. } => Some(source),
            #[cfg(not(target_arch = "wasm32"))]
            Self::HostUnavailable(error) => Some(error),
            #[cfg(any(target_os = "macos", target_os = "ios"))]
            Self::PhaseOutputOnly => None,
            Self::NotCompiled(_) | Self::UnknownBackend(_) => None,
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub struct DeviceRoute {
    pub buffering: crate::AudioStreamBuffering,
    pub id: String,
    pub name: String,
}

#[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
pub fn stream_creation_timeout(device: &cpal::Device) -> Option<std::time::Duration> {
    #[cfg(all(
        feature = "pulseaudio",
        any(
            target_os = "linux",
            target_os = "dragonfly",
            target_os = "freebsd",
            target_os = "netbsd"
        )
    ))]
    if matches!(device.as_inner(), cpal::platform::DeviceInner::PulseAudio(_)) {
        return Some(std::time::Duration::from_secs(2));
    }
    let _ = device;
    None
}

#[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
pub fn stream_route(stream: &cpal::Stream) -> Option<DeviceRoute> {
    // cpal 0.18.2 tells no host's stream which device it plays on, PulseAudio
    // included, so no stream reports its route yet.
    let _ = stream;
    None
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum AudioBackend {
    #[serde(rename = "coreaudio")]
    CoreAudio = 0,
    #[serde(rename = "wasapi")]
    Wasapi = 1,
    #[serde(rename = "alsa")]
    Alsa = 2,
    #[serde(rename = "aaudio")]
    AAudio = 3,
    #[serde(rename = "webaudio")]
    WebAudio = 4,
    #[serde(rename = "asio")]
    Asio = 5,
    #[serde(rename = "jack")]
    Jack = 6,
    #[serde(rename = "pipewire")]
    PipeWire = 7,
    #[serde(rename = "pulseaudio")]
    PulseAudio = 8,
    #[serde(rename = "phase")]
    Phase = 9,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AudioBackendInfo {
    pub backend: AudioBackend,
    pub compiled: bool,
    /// The host reports availability; permission, server and device opening can still fail.
    pub available: bool,
    pub is_default: bool,
    pub input: bool,
    pub output: bool,
    /// Native stream rate and buffer size are chosen by an external server.
    /// The mixer and capture reader can still resample to application rates.
    pub server_controls_rate_and_buffer: bool,
    /// Input and output on the same driver/server must share their native rate
    /// and buffer size. This does not require equal channel counts.
    pub shared_duplex_rate_and_buffer: bool,
    /// Native stream ports can be connected by an external graph client.
    pub external_port_routing: bool,
}

impl AudioBackend {
    pub const ALL: [Self; 10] = [
        Self::CoreAudio,
        Self::Wasapi,
        Self::Alsa,
        Self::AAudio,
        Self::WebAudio,
        Self::Asio,
        Self::Jack,
        Self::PipeWire,
        Self::PulseAudio,
        Self::Phase,
    ];

    pub const fn id(self) -> &'static str {
        match self {
            Self::CoreAudio => "coreaudio",
            Self::Wasapi => "wasapi",
            Self::Alsa => "alsa",
            Self::AAudio => "aaudio",
            Self::WebAudio => "webaudio",
            Self::Asio => "asio",
            Self::Jack => "jack",
            Self::PipeWire => "pipewire",
            Self::PulseAudio => "pulseaudio",
            Self::Phase => "phase",
        }
    }

    pub fn from_device_id(id: &str) -> Option<Self> {
        let (backend, device) = id.split_once(':')?;
        if device.is_empty() {
            return None;
        }
        Self::ALL.into_iter().find(|value| value.id() == backend)
    }

    pub fn enumerate() -> Vec<AudioBackendInfo> {
        let available = cpal::available_hosts();
        let default = cpal::default_host().id();
        Self::ALL
            .into_iter()
            .map(|backend| {
                #[cfg(any(target_os = "macos", target_os = "ios"))]
                if backend == Self::Phase {
                    return AudioBackendInfo {
                        backend,
                        compiled: true,
                        available: phase::available(),
                        is_default: false,
                        input: false,
                        output: true,
                        server_controls_rate_and_buffer: false,
                        shared_duplex_rate_and_buffer: false,
                        external_port_routing: false,
                    };
                }
                let host = backend.host_id();
                let compiled = host.is_some();
                AudioBackendInfo {
                    backend,
                    compiled,
                    available: host.is_some_and(|id| available.contains(&id)),
                    is_default: host == Some(default),
                    input: compiled,
                    output: compiled,
                    server_controls_rate_and_buffer: compiled && backend == Self::Jack,
                    shared_duplex_rate_and_buffer: compiled && matches!(backend, Self::Asio | Self::Jack),
                    external_port_routing: compiled && matches!(backend, Self::Jack | Self::PipeWire),
                }
            })
            .collect()
    }
    pub fn host_id(self) -> Option<cpal::HostId> {
        cpal::ALL_HOSTS
            .iter()
            .copied()
            .find(|id| id.name().eq_ignore_ascii_case(self.id()))
    }
}

impl crate::AudioMixerSettings {
    pub(crate) fn default_output_config(&self) -> Self {
        Self {
            output_backend: self
                .output_backend
                .or_else(|| self.output_device.as_deref().and_then(AudioBackend::from_device_id)),
            output_device: None,
            ..self.clone()
        }
    }
}

/// The error a browser output without device selection reports.
pub fn web_error() -> AudioError {
    AudioError::Device("output device selection is not supported by this browser output".into())
}

#[cfg(any(test, target_arch = "wasm32"))]
pub fn validate_web_output(backend: Option<AudioBackend>, device: Option<&str>) -> Result<(), AudioError> {
    if backend.is_some_and(|backend| backend != AudioBackend::WebAudio) {
        return Err(AudioError::Device(
            "only the webaudio backend is available in a browser".into(),
        ));
    }
    if let Some(device) = device {
        browser_device(device)?;
    }
    Ok(())
}

impl TryFrom<u8> for AudioBackend {
    type Error = AudioError;

    fn try_from(value: u8) -> Result<Self, Self::Error> {
        Self::ALL
            .get(usize::from(value))
            .copied()
            .ok_or(AudioError::InvalidParameter {
                name: "backend",
                reason: "unknown audio backend",
            })
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn host_for(backend: Option<AudioBackend>, device: Option<&str>) -> Result<cpal::Host, AudioBackendError> {
    use std::str::FromStr;
    if let Some(backend) = backend {
        backend
            .validate_device(device)
            .map_err(AudioBackendError::InvalidDevice)?;
    }
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    if backend.or_else(|| device.and_then(AudioBackend::from_device_id)) == Some(AudioBackend::Phase) {
        return Err(AudioBackendError::PhaseOutputOnly);
    }
    let device_host = device
        .map(|id| {
            cpal::DeviceId::from_str(id).map_err(|source| AudioBackendError::InvalidDeviceId {
                device: id.to_owned(),
                source,
            })
        })
        .transpose()?
        .map(|id| id.host());
    let host = match backend {
        Some(backend) => Some(backend.host_id().ok_or(AudioBackendError::NotCompiled(backend))?),
        None => device_host,
    };
    match host {
        Some(id) => cpal::host_from_id(id).map_err(AudioBackendError::HostUnavailable),
        None => Ok(cpal::default_host()),
    }
}

#[cfg(any(test, target_arch = "wasm32"))]
pub fn browser_device(id: &str) -> Result<&str, AudioError> {
    id.strip_prefix("webaudio:")
        .filter(|id| !id.is_empty())
        .ok_or(AudioError::InvalidParameter {
            name: "device",
            reason: "browser device identity must start with webaudio:",
        })
}

#[cfg(test)]
#[path = "tests/backend.rs"]
mod tests;

pub trait AudioBackendInternal: Sized {
    fn from_host(id: cpal::HostId) -> Result<Self, AudioError>;

    fn validate_device(self, device: Option<&str>) -> Result<(), AudioError>;
}

impl AudioBackendInternal for AudioBackend {
    fn from_host(id: cpal::HostId) -> Result<Self, AudioError> {
        Self::ALL
            .into_iter()
            .find(|backend| backend.host_id() == Some(id))
            .ok_or_else(|| AudioError::Device(format!("unsupported audio backend {id}")))
    }

    fn validate_device(self, device: Option<&str>) -> Result<(), AudioError> {
        if device.is_some_and(|device| Self::from_device_id(device) != Some(self)) {
            return Err(AudioError::InvalidParameter {
                name: "backend",
                reason: "device identity must belong to the selected backend",
            });
        }
        Ok(())
    }
}

#[cfg(any(target_os = "macos", target_os = "ios"))]
pub mod phase;
