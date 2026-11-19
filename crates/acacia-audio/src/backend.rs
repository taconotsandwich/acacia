use crate::AudioError;

#[cfg(not(target_arch = "wasm32"))]
pub(crate) struct DeviceRoute {
    pub(crate) buffering: crate::AudioStreamBuffering,
    pub(crate) id: String,
    pub(crate) name: String,
}

#[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
pub(crate) fn stream_creation_timeout(device: &cpal::Device) -> Option<std::time::Duration> {
    #[cfg(all(
        feature = "pulseaudio",
        any(
            target_os = "linux",
            target_os = "dragonfly",
            target_os = "freebsd",
            target_os = "netbsd"
        )
    ))]
    if matches!(
        device.as_inner(),
        cpal::platform::DeviceInner::PulseAudio(_)
    ) {
        return Some(std::time::Duration::from_secs(2));
    }
    let _ = device;
    None
}

#[cfg(not(any(target_arch = "wasm32", target_os = "ios")))]
pub(crate) fn stream_route(stream: &cpal::Stream) -> Option<DeviceRoute> {
    #[cfg(all(
        feature = "pulseaudio",
        any(
            target_os = "linux",
            target_os = "dragonfly",
            target_os = "freebsd",
            target_os = "netbsd"
        )
    ))]
    if let cpal::platform::StreamInner::PulseAudio(native) = stream.as_inner() {
        use cpal::traits::DeviceTrait;
        let device = native.current_device().ok()?;
        return Some(DeviceRoute {
            buffering: crate::buffering::stream_buffering(stream, None),
            id: device.id().ok()?.to_string(),
            name: device.description().ok()?.name().to_owned(),
        });
    }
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
                        available: crate::output::phase::available(),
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
                    shared_duplex_rate_and_buffer: compiled
                        && matches!(backend, Self::Asio | Self::Jack),
                    external_port_routing: compiled
                        && matches!(backend, Self::Jack | Self::PipeWire),
                }
            })
            .collect()
    }

    pub(crate) fn host_id(self) -> Option<cpal::HostId> {
        cpal::ALL_HOSTS
            .iter()
            .copied()
            .find(|id| id.name().eq_ignore_ascii_case(self.id()))
    }

    pub(crate) fn from_host(id: cpal::HostId) -> Result<Self, AudioError> {
        Self::ALL
            .into_iter()
            .find(|backend| backend.host_id() == Some(id))
            .ok_or_else(|| AudioError::Device(format!("unsupported audio backend {id}")))
    }

    pub(crate) fn validate_device(self, device: Option<&str>) -> Result<(), AudioError> {
        if device.is_some_and(|device| Self::from_device_id(device) != Some(self)) {
            return Err(AudioError::InvalidParameter {
                name: "backend",
                reason: "device identity must belong to the selected backend",
            });
        }
        Ok(())
    }
}

impl crate::AudioConfig {
    pub(crate) fn default_output_config(&self) -> Self {
        Self {
            output_backend: self.output_backend.or_else(|| {
                self.output_device
                    .as_deref()
                    .and_then(AudioBackend::from_device_id)
            }),
            output_device: None,
            ..self.clone()
        }
    }
}

#[cfg(any(test, target_arch = "wasm32"))]
pub(crate) fn validate_web_output(
    backend: Option<AudioBackend>,
    device: Option<&str>,
) -> Result<(), AudioError> {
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
pub(crate) fn host_for(
    backend: Option<AudioBackend>,
    device: Option<&str>,
) -> Result<cpal::Host, String> {
    use std::str::FromStr;
    if let Some(backend) = backend {
        backend
            .validate_device(device)
            .map_err(|error| error.to_string())?;
    }
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    if backend.or_else(|| device.and_then(AudioBackend::from_device_id))
        == Some(AudioBackend::Phase)
    {
        return Err(
            "PHASE provides output only; select an input-capable backend for capture".into(),
        );
    }
    let device_host = device
        .map(|id| {
            cpal::DeviceId::from_str(id).map_err(|error| format!("audio device {id:?}: {error}"))
        })
        .transpose()?
        .map(|id| id.host());
    let host = match backend {
        Some(backend) => Some(backend.host_id().ok_or_else(|| {
            format!(
                "audio backend {} is not compiled for this target",
                backend.id()
            )
        })?),
        None => device_host,
    };
    match host {
        Some(id) => cpal::host_from_id(id).map_err(|error| error.to_string()),
        None => Ok(cpal::default_host()),
    }
}

#[cfg(any(test, target_arch = "wasm32"))]
pub(crate) fn browser_device(id: &str) -> Result<&str, AudioError> {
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
