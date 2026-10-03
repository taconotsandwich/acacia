//! The output device behind the state: what is open, and requests to move
//! it that the plugin applies between frames.

use crate::output::AudioOutputFormat;
use crate::{AudioBackend, AudioError};

use super::AudioState;

pub(crate) struct OutputRequest {
    pub(crate) device: Option<String>,
    pub(crate) backend: Option<AudioBackend>,
}

impl AudioState {
    pub fn mix_layout(&self) -> Option<crate::SpeakerLayout> {
        self.render_resources()
            .map(|resources| resources.mix_layout.as_ref().clone())
    }

    /// The renderer's fixed rate and channel count, including offline output.
    /// Device switches convert from this format; DSP samples and PCM taps keep
    /// using it. `None` when no renderer has been installed.
    pub fn mix_format(&self) -> Option<crate::AudioPcmFormat> {
        self.render_resources()
            .map(|resources| crate::AudioPcmFormat {
                sample_rate: resources.sample_rate,
                channels: resources.limits.out_channels as u16,
            })
    }

    /// The device and format the output runs on; `None` without an open
    /// output.
    pub fn output_format(&self) -> Option<&AudioOutputFormat> {
        self.output.as_ref()
    }

    pub(crate) fn set_output_format(&mut self, output: Option<AudioOutputFormat>) {
        self.output = output;
    }

    pub(crate) fn set_output_device(&mut self, device: Option<String>, backend: AudioBackend) {
        self.runtime_config.output_device = device;
        self.runtime_config.output_backend = Some(backend);
    }

    /// Ask for the output to move to `device`, an `AudioDeviceInfo::id`, or
    /// to the host default. The plugin applies it before the next frame's
    /// update and sends `AudioNotice::OutputDeviceChanged` or
    /// `AudioNotice::OutputDeviceFailed`; `output_error` keeps a failure.
    /// Live voices and mixer state survive device changes. Browser selection
    /// completes asynchronously; rapid pending requests coalesce to the latest
    /// target. Permission or device availability can still reject a supported request.
    /// `backend` selects a host explicitly; `None` infers it from the device id,
    /// or uses the platform default when no device is supplied.
    pub fn switch_output_device(
        &mut self,
        device: Option<&str>,
        backend: Option<AudioBackend>,
    ) -> Result<(), AudioError> {
        validate_device_request(device, backend)?;
        if cfg!(target_arch = "wasm32") && !self.output_device_selection_supported() {
            return Err(web_error());
        }
        if self.runtime_control.is_none() {
            return Err(AudioError::Device("audio has no output runtime".into()));
        }
        self.pending_output_device = Some(OutputRequest {
            device: device.map(str::to_owned),
            backend,
        });
        self.output_error = None;
        Ok(())
    }

    /// Whether this runtime supports explicit output-device selection. False
    /// without an output runtime or when the browser lacks `AudioContext.setSinkId`.
    /// This reports API support, not permission or availability of a particular device.
    pub fn output_device_selection_supported(&self) -> bool {
        self.runtime_control.as_ref().is_some_and(|control| {
            control.current_generation() == self.runtime_generation
                && control
                    .output_selection_supported
                    .load(std::sync::atomic::Ordering::Acquire)
        })
    }

    /// The last device-switch or automatic-recovery failure. Cleared by a new
    /// explicit request or successful recovery. Native output loss retries the
    /// selected device, then the host default, without resetting the mixer.
    pub fn output_error(&self) -> Option<&str> {
        self.output_error.as_deref()
    }

    pub(crate) fn set_output_error(&mut self, error: Option<String>) {
        self.output_error = error;
    }

    pub(crate) fn take_output_request(&mut self) -> Option<OutputRequest> {
        self.pending_output_device.take()
    }
}

pub(crate) fn validate_device_request(
    device: Option<&str>,
    backend: Option<AudioBackend>,
) -> Result<(), AudioError> {
    if device.is_some_and(|id| id.trim().is_empty()) {
        return Err(AudioError::InvalidParameter {
            name: "device",
            reason: "must name a device or be None",
        });
    }
    if let Some(backend) = backend {
        backend.validate_device(device)?;
    }
    #[cfg(target_arch = "wasm32")]
    crate::backend::validate_web_output(backend, device)?;
    Ok(())
}

pub(crate) fn web_error() -> AudioError {
    AudioError::Device("output device selection is not supported by this browser output".into())
}
