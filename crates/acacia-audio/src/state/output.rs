//! The output device behind the state: what is open, and requests to move
//! it that the plugin applies between frames.

use crate::AudioError;
use crate::output::AudioOutputFormat;

use super::AudioState;

impl AudioState {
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

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn set_output_device(&mut self, device: Option<String>) {
        self.runtime_config.output_device = device;
    }

    /// Ask for the output to move to `device`, an `AudioDeviceInfo::id`, or
    /// to the host default. The plugin applies it before the next frame's
    /// update and sends `AudioNotice::OutputDeviceChanged` or
    /// `AudioNotice::OutputDeviceFailed`; `output_error` keeps a failure.
    /// Live voices and mixer state survive device changes. The web has one output and
    /// refuses the request.
    pub fn switch_output_device(&mut self, device: Option<&str>) -> Result<(), AudioError> {
        validate_device_request(device)?;
        if cfg!(target_arch = "wasm32") {
            return Err(web_error());
        }
        if self.runtime_control.is_none() {
            return Err(AudioError::Device("audio has no output runtime".into()));
        }
        self.pending_output_device = Some(device.map(str::to_owned));
        self.output_error = None;
        Ok(())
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

    pub(crate) fn take_output_request(&mut self) -> Option<Option<String>> {
        self.pending_output_device.take()
    }
}

pub(crate) fn validate_device_request(device: Option<&str>) -> Result<(), AudioError> {
    if device.is_some_and(|id| id.trim().is_empty()) {
        return Err(AudioError::InvalidParameter {
            name: "device",
            reason: "must name a device or be None",
        });
    }
    Ok(())
}

pub(crate) fn web_error() -> AudioError {
    AudioError::Device("output device selection is not available on the web".into())
}
