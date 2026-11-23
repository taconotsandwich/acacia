//! The output device behind the state: what is open, and requests to move
//! it that the plugin applies between frames.

use crate::output::AudioOutputFormat;
use acacia_audio_core::AudioError;
use acacia_audio_mixer::backend::AudioBackend;
use acacia_audio_mixer::backend::AudioBackendInternal;

use super::AudioState;

#[cfg(feature = "test-support")]
pub mod haptics;

#[cfg(not(feature = "test-support"))]
mod haptics;
pub use haptics::HapticMotors;

pub mod objects;

pub mod secondary;

pub mod soundfield;

pub struct OutputRequest {
    pub device: Option<String>,
    pub backend: Option<AudioBackend>,
}

impl AudioState {
    pub fn output_fallback_backend(&self) -> Option<AudioBackend> {
        self.runtime_config.output_fallback_backend
    }

    pub fn set_output_fallback_backend(
        &mut self,
        backend: Option<AudioBackend>,
    ) -> Result<(), AudioError> {
        self.output_access()?;
        self.runtime_config.output_fallback_backend = backend;
        Ok(())
    }

    /// The active renderer's mode, or `None` when no renderer is installed.
    pub fn output_mode(&self) -> Option<acacia_audio_mixer::AudioOutputMode> {
        let output = self.output_access().ok()?;
        Some(output.mode())
    }

    /// Request a mode change before the next frame. Browser worker handoff
    /// can take additional frames. The active mode changes only on completion.
    pub fn set_output_mode(
        &mut self,
        mode: acacia_audio_mixer::AudioOutputMode,
    ) -> Result<(), AudioError> {
        self.output_access()?;
        self.pending_output_mode = Some(mode);
        self.pending_output_device = None;
        self.output_error = None;
        Ok(())
    }

    pub fn output_mode_pending(&self) -> bool {
        self.pending_output_mode.is_some()
    }

    /// Fill whole interleaved frames at `mix_format`. The clock advances by
    /// exactly those frames; user pause fills silence without advancing it.
    /// Realtime output and an in-flight mode switch reject manual rendering.
    pub fn render_into(&self, output: &mut [f32]) -> Result<(), AudioError> {
        if self.output_mode_pending() {
            return Err(AudioError::Device(
                "audio output mode change is pending".into(),
            ));
        }
        self.output_access()?.render_into(output)
    }

    /// Allocate and render `frames` at the fixed mixer format.
    pub fn render(&self, frames: usize) -> Result<Vec<f32>, AudioError> {
        let format = self
            .mix_format()
            .ok_or_else(|| AudioError::Device("audio has no renderer".into()))?;
        let count = frames.checked_mul(usize::from(format.channels)).ok_or(
            AudioError::InvalidParameter {
                name: "frames",
                reason: "manual render size overflow",
            },
        )?;
        let mut output = Vec::new();
        output
            .try_reserve_exact(count)
            .map_err(|_| AudioError::InvalidParameter {
                name: "frames",
                reason: "manual render buffer cannot be allocated",
            })?;
        output.resize(count, 0.0);
        self.render_into(&mut output)?;
        Ok(output)
    }

    pub fn mix_layout(&self) -> Option<acacia_audio_core::SpeakerLayout> {
        self.render_resources()
            .map(|resources| resources.mix_layout.layout().clone())
    }

    /// The renderer's fixed rate and channel count, including offline output.
    /// Device switches convert from this format; DSP samples and PCM taps keep
    /// using it. `None` when no renderer has been installed.
    pub fn mix_format(&self) -> Option<acacia_audio_mixer::pcm::AudioPcmFormat> {
        self.render_resources()
            .map(|resources| acacia_audio_mixer::pcm::AudioPcmFormat {
                sample_rate: resources.sample_rate,
                channels: resources.limits.out_channels as u16,
            })
    }

    /// The device and format the output runs on; `None` without an open
    /// output.
    pub fn output_format(&self) -> Option<&AudioOutputFormat> {
        self.output.as_ref()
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
}

pub fn validate_device_request(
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
    acacia_audio_mixer::backend::validate_web_output(backend, device)?;
    Ok(())
}

pub fn web_error() -> AudioError {
    AudioError::Device("output device selection is not supported by this browser output".into())
}
test_access! {

#[derive(Default)]
pub(crate) struct OutputState {
    haptics: haptics::HapticBuses,
    objects: objects::AudioObjects,
#[cfg(feature="test-support")]
    pub secondaries: Vec<secondary::SecondaryOutput>,
#[cfg(not(feature="test-support"))]
    secondaries: Vec<secondary::SecondaryOutput>,
}
}

pub trait AudioStateInternal: Sized {
    fn finish_output_mode(&mut self, mode: acacia_audio_mixer::AudioOutputMode, succeeded: bool);

    fn output_access(&self) -> Result<std::sync::Arc<crate::output::OutputAccess>, AudioError>;

    fn requested_output_mode(&self) -> Option<acacia_audio_mixer::AudioOutputMode>;

    fn set_output_device(&mut self, device: Option<String>, backend: AudioBackend);

    fn set_output_error(&mut self, error: Option<String>);

    fn set_output_format(&mut self, output: Option<AudioOutputFormat>);

    fn take_output_request(&mut self) -> Option<OutputRequest>;
}

impl AudioStateInternal for AudioState {
    fn finish_output_mode(&mut self, mode: acacia_audio_mixer::AudioOutputMode, succeeded: bool) {
        if self.pending_output_mode == Some(mode) {
            self.pending_output_mode = None;
        }
        if succeeded {
            self.runtime_config.output_mode = mode;
        }
    }

    fn output_access(&self) -> Result<std::sync::Arc<crate::output::OutputAccess>, AudioError> {
        self.runtime_control
            .as_ref()
            .filter(|control| control.current_generation() == self.runtime_generation)
            .and_then(|control| control.output_access())
            .ok_or_else(|| AudioError::Device("audio renderer is unavailable or retired".into()))
    }

    fn requested_output_mode(&self) -> Option<acacia_audio_mixer::AudioOutputMode> {
        self.pending_output_mode
    }

    fn set_output_device(&mut self, device: Option<String>, backend: AudioBackend) {
        self.runtime_config.output_device = device;
        self.runtime_config.output_backend = Some(backend);
        self.runtime_config.output_mode = acacia_audio_mixer::AudioOutputMode::Realtime;
    }

    fn set_output_error(&mut self, error: Option<String>) {
        self.output_error = error;
    }

    fn set_output_format(&mut self, output: Option<AudioOutputFormat>) {
        self.output = output;
    }

    fn take_output_request(&mut self) -> Option<OutputRequest> {
        self.pending_output_device.take()
    }
}
