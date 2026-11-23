use super::*;
use acacia_audio_mixer::backend::AudioBackendInternal;
#[cfg(any(target_os = "macos", target_os = "ios"))]
use acacia_audio_mixer::config::AudioConfigInternal;
test_access! {

pub(in crate::output) enum OutputDevice {
    Native(cpal::Device),
    #[cfg(any(target_os = "macos", target_os = "ios"))]
    Phase(acacia_audio_core::SpeakerLayout),
}
}

test_access! {

pub(in crate::output) struct DeviceSpec {
    pub(in crate::output) device: OutputDevice,
    pub(in crate::output) selected: cpal::SupportedStreamConfig,
    pub(in crate::output) format: AudioOutputFormat,
}
}

impl DeviceSpec {
    pub(in crate::output) fn current_format(&self) -> Result<cpal::SupportedStreamConfig, String> {
        #[cfg(not(any(target_os = "macos", target_os = "ios")))]
        let OutputDevice::Native(device) = &self.device;
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        let device = match &self.device {
            OutputDevice::Native(device) => device,
            OutputDevice::Phase(_) => return Ok(self.selected),
        };
        let default = device.default_output_config().map_err(|e| e.to_string())?;
        let supported = device
            .supported_output_configs()
            .map(|configs| configs.collect::<Vec<_>>())
            .unwrap_or_default();
        select_stream_config(default.sample_rate(), default, &supported)
            .ok_or_else(|| "device has no supported PCM configuration at its current rate".into())
    }

    pub(in crate::output) fn select(
        config: &AudioConfig,
        required: Option<acacia_audio_mixer::pcm::AudioPcmFormat>,
    ) -> Result<Self, String> {
        #[cfg(any(target_os = "macos", target_os = "ios"))]
        if config.output_backend.or_else(|| {
            config
                .output_device
                .as_deref()
                .and_then(acacia_audio_mixer::backend::AudioBackend::from_device_id)
        }) == Some(acacia_audio_mixer::backend::AudioBackend::Phase)
        {
            super::super::phase::validate_device(config.output_device.as_deref())?;
            let format = required.unwrap_or(acacia_audio_mixer::pcm::AudioPcmFormat {
                sample_rate: config.sample_rate,
                channels: config.resolved_mix_layout(2).channels() as u16,
            });
            let layout = super::super::phase::output_layout(
                &config.resolved_mix_layout(usize::from(format.channels)),
            )?;
            let channels = layout.channels() as u16;
            let selected = cpal::SupportedStreamConfig::new(
                channels,
                format.sample_rate,
                cpal::SupportedBufferSize::Unknown,
                cpal::SampleFormat::F32,
            );
            return Ok(Self {
                device: OutputDevice::Phase(layout),
                selected,
                format: AudioOutputFormat {
                    buffering: Default::default(),
                    backend: acacia_audio_mixer::backend::AudioBackend::Phase,
                    device_id: super::super::phase::DEVICE_ID.into(),
                    device_name: super::super::phase::DEVICE_NAME.into(),
                    sample_rate: format.sample_rate,
                    channels,
                },
            });
        }
        #[cfg(not(target_arch = "wasm32"))]
        let host = acacia_audio_mixer::backend::host_for(
            config.output_backend,
            config.output_device.as_deref(),
        )?;
        #[cfg(target_arch = "wasm32")]
        let host = {
            acacia_audio_mixer::backend::validate_web_output(
                config.output_backend,
                config.output_device.as_deref(),
            )
            .map_err(|error| error.to_string())?;
            cpal::default_host()
        };
        #[cfg(not(target_arch = "wasm32"))]
        let device = crate::devices::find_native_device(
            &host,
            crate::AudioDeviceKind::Output,
            config.output_device.as_deref(),
        )?;
        #[cfg(target_arch = "wasm32")]
        let device = host
            .default_output_device()
            .ok_or_else(|| "no default audio output device found".to_string())?;
        let default = device
            .default_output_config()
            .map_err(|e| format!("failed to get default output config: {e}"))?;
        let supported = device
            .supported_output_configs()
            .map(|configs| configs.collect::<Vec<_>>())
            .unwrap_or_default();
        let selected = required.and_then(|format| {
            crate::device_config::config_at_rate(format.sample_rate, format.channels, default, &supported)
                .filter(|candidate| candidate.channels() == format.channels)
        }).or_else(|| select_stream_config(config.sample_rate, default, &supported))
            .ok_or_else(|| format!("output device has no supported PCM configuration at {} Hz or its default rate {} Hz", config.sample_rate, default.sample_rate()))?;
        let format = AudioOutputFormat {
            buffering: Default::default(),
            backend: acacia_audio_mixer::backend::AudioBackend::from_host(host.id())
                .map_err(|error| error.to_string())?,
            device_id: device.id().map(|id| id.to_string()).unwrap_or_default(),
            device_name: device.description().map_or_else(
                |_| device.to_string(),
                |description| description.name().to_owned(),
            ),
            sample_rate: selected.sample_rate(),
            channels: selected.channels(),
        };
        Ok(Self {
            device: OutputDevice::Native(device),
            selected,
            format,
        })
    }
}
