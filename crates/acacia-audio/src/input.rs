//! Microphone capture.
//!
//! [`AudioInput`] opens one input device through the host (cpal natively,
//! `getUserMedia` on the web) and hands its frames to the game through a
//! ring buffer. The device callback writes into the ring and stamps every
//! block with the output DSP clock, so a frame can be placed against what
//! the mixer was playing when it arrived. The game reads whole frames at the
//! rate and channel count it asked for; when the device runs at another rate
//! or width the frames pass through the same resampler streamed voices use.
//! A device that stops delivering closes the capture and raises one
//! `AudioNotice::InputDeviceLost`.
//!
//! Platforms that let the user decide about the microphone report where that
//! stands through [`AudioInput::permission`]; [`AudioInput::request_permission`]
//! asks, and a capture only starts once the permission is granted.
//!
//! The microphone can also be heard: [`AudioInput::monitor`] plays it as a
//! voice on a bus, fed straight from the device callback, while `read` keeps
//! delivering the same frames to the game.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use acacia_ecs::{EventWriter, ResMut};

use crate::state::AudioClock;
use crate::voice::stream::StreamingVoiceProducer;
use crate::{AudioError, AudioNotice};

use convert::Converter;
use monitor::Monitor;
use permission::Permission;
use ring::{CaptureReader, CaptureShared};

pub use monitor::AudioInputMonitorOptions;
pub use permission::AudioInputPermission;
#[cfg(all(not(test), target_os = "android"))]
pub use permission::set_android_activity;

mod convert;
#[cfg(target_os = "ios")]
mod ios;
mod monitor;
#[cfg(not(target_arch = "wasm32"))]
mod native;
mod permission;
mod ring;
#[cfg(target_arch = "wasm32")]
mod web;

#[cfg(not(target_arch = "wasm32"))]
use native as backend;
#[cfg(target_arch = "wasm32")]
use web as backend;

/// The widest frame the converter folds, from the resampler's frame width.
pub(crate) const MAX_CHANNELS: u16 = 8;

/// How to open the input device.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioInputOptions {
    /// The `AudioDeviceInfo::id` of an input device; `None` takes the host
    /// default.
    pub device: Option<String>,
    /// Channels that `read` delivers; 0 keeps the device's own count (mono
    /// on the web, where the browser mixes the track to the count asked for).
    pub channels: u16,
    /// Sample rate that `read` delivers; `None` follows the output clock,
    /// which needs no resampling when the device runs at the same rate.
    pub sample_rate: Option<u32>,
    /// How much audio the ring holds, at the device rate, before frames drop.
    pub latency_ms: u32,
    /// Frames per device callback (per block the browser posts on the web);
    /// 0 leaves the choice to the host.
    pub buffer_size: u32,
}

impl Default for AudioInputOptions {
    fn default() -> Self {
        Self {
            device: None,
            channels: 1,
            sample_rate: None,
            latency_ms: 500,
            buffer_size: 0,
        }
    }
}

impl AudioInputOptions {
    fn validate(&self) -> Result<(), AudioError> {
        if self.device.as_deref() == Some("") {
            return Err(AudioError::InvalidParameter {
                name: "device",
                reason: "must name a device or be None",
            });
        }
        if self.channels > MAX_CHANNELS {
            return Err(AudioError::InvalidParameter {
                name: "channels",
                reason: "must be at most 8",
            });
        }
        if self.sample_rate == Some(0) {
            return Err(AudioError::InvalidParameter {
                name: "sample_rate",
                reason: "must be above zero",
            });
        }
        if self.latency_ms == 0 {
            return Err(AudioError::InvalidParameter {
                name: "latency_ms",
                reason: "must be longer than zero",
            });
        }
        Ok(())
    }
}

/// The format of an open capture on both sides of the conversion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AudioInputFormat {
    pub device_id: String,
    pub device_name: String,
    pub device_sample_rate: u32,
    pub device_channels: u16,
    /// The rate `read` delivers.
    pub sample_rate: u32,
    /// The channels `read` delivers.
    pub channels: u16,
}

/// Where the capture stands, in device frames.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AudioInputPosition {
    /// Frames that entered the ring since the capture started.
    pub captured: u64,
    /// Frames the game has read out.
    pub consumed: u64,
    /// The output DSP clock when the newest block arrived.
    pub dsp_sample: u64,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct AudioInputDiagnostics {
    /// Frames dropped because the ring was full.
    pub overflow_frames: u64,
    /// Device blocks that dropped at least one frame.
    pub overflows: u64,
    /// Frames the monitor voice had no room to queue.
    pub monitor_overflow_frames: u64,
    /// Frames the mixer needed for the monitor voice before the microphone
    /// delivered them.
    pub monitor_underrun_frames: u64,
}

/// The device as the backend opened it.
struct DeviceFormat {
    id: String,
    name: String,
    channels: u16,
    sample_rate: u32,
}

struct Opened {
    owner: backend::Owner,
    reader: CaptureReader,
    device: DeviceFormat,
}

struct Capture {
    /// Keeps the device stream alive; tests run without one.
    _owner: Option<backend::Owner>,
    /// The consumer is `Send` but not `Sync`; the lock makes the resource
    /// shareable and is never contended.
    reader: Mutex<CaptureReader>,
    shared: Arc<CaptureShared>,
    converter: Option<Converter>,
    format: AudioInputFormat,
    monitor: Option<Monitor>,
}

impl Capture {
    fn reader(&self) -> MutexGuard<'_, CaptureReader> {
        self.reader.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn lost(&self) -> bool {
        self.shared.lost()
    }

    fn error(&self) -> Option<String> {
        self.shared.error()
    }

    fn read(&mut self, out: &mut [f32]) -> usize {
        let reader = self
            .reader
            .get_mut()
            .unwrap_or_else(PoisonError::into_inner);
        match &mut self.converter {
            Some(converter) => converter.read(reader, out),
            None => reader.pop_frames(out),
        }
    }
}

/// The microphone, as the resource the plugin registers.
pub struct AudioInput {
    capture: Option<Capture>,
    /// Monitor rings the mixer may still be playing out.
    retired: Vec<StreamingVoiceProducer>,
    error: Option<String>,
    lost_pending: bool,
    permission: Permission,
    /// As of the last poll or request.
    permission_state: AudioInputPermission,
    /// What the last `AudioNotice::InputPermission` said.
    permission_notified: AudioInputPermission,
}

impl acacia_ecs::Resource for AudioInput {}

impl Default for AudioInput {
    fn default() -> Self {
        Self::new()
    }
}

impl AudioInput {
    // Permission carries state on Apple, Android and the web.
    #[allow(clippy::default_constructed_unit_structs)]
    pub fn new() -> Self {
        let mut input = Self {
            capture: None,
            retired: Vec::new(),
            error: None,
            lost_pending: false,
            permission: Permission::default(),
            permission_state: AudioInputPermission::Undetermined,
            permission_notified: AudioInputPermission::Undetermined,
        };
        input.refresh_permission();
        input.permission_notified = input.permission_state;
        input
    }

    /// Whether the app may open the microphone, as of this frame. Linux and
    /// Windows always grant it.
    pub fn permission(&self) -> AudioInputPermission {
        self.permission_state
    }

    /// Ask the user for the microphone. An undetermined permission turns
    /// `Pending` and the answer arrives as `AudioNotice::InputPermission`;
    /// a granted or pending one needs nothing. Android asks again after one
    /// refusal; a permission the platform will not ask for any more fails
    /// with `AudioError::InputPermission(Denied)`, and the user has to grant
    /// it in the system settings.
    pub fn request_permission(&mut self) -> Result<(), AudioError> {
        let outcome = self.permission.request();
        self.refresh_permission();
        outcome
    }

    fn refresh_permission(&mut self) {
        match self.permission.poll() {
            Ok(state) => self.permission_state = state,
            Err(message) => self.error = Some(message),
        }
    }

    /// Whether the permission changed since the last notice.
    pub(crate) fn take_permission_change(&mut self) -> Option<AudioInputPermission> {
        self.refresh_permission();
        (self.permission_state != self.permission_notified).then(|| {
            self.permission_notified = self.permission_state;
            self.permission_state
        })
    }

    /// Open the device and start capturing. A running capture stops first.
    /// The options are checked before the host is touched, then the
    /// permission: anything but `Granted` fails with
    /// `AudioError::InputPermission`. On the web the stream opens after the
    /// call returns, so a device that fails to open shows up as a lost one.
    pub fn start(
        &mut self,
        options: &AudioInputOptions,
        clock: &AudioClock,
    ) -> Result<(), AudioError> {
        options.validate()?;
        self.refresh_permission();
        if self.permission_state != AudioInputPermission::Granted {
            return Err(AudioError::InputPermission(self.permission_state));
        }
        self.stop();
        let sample_rate = options.sample_rate.unwrap_or_else(|| clock.0.sample_rate());
        let opened = backend::open(options, Arc::clone(&clock.0), sample_rate)?;
        let device = opened.device;
        let channels = if options.channels == 0 {
            device.channels
        } else {
            options.channels
        };
        let format = AudioInputFormat {
            device_id: device.id,
            device_name: device.name,
            device_sample_rate: device.sample_rate,
            device_channels: device.channels,
            sample_rate,
            channels,
        };
        let converter = Converter::between(&format)?;
        let shared = Arc::clone(opened.reader.shared());
        self.capture = Some(Capture {
            _owner: Some(opened.owner),
            reader: Mutex::new(opened.reader),
            shared,
            converter,
            format,
            monitor: None,
        });
        self.error = None;
        Ok(())
    }

    /// Close the device. Frames still in the ring are gone; a monitor voice
    /// plays out what it has queued and ends.
    pub fn stop(&mut self) {
        self.retire_monitor();
        self.capture = None;
    }

    pub fn is_capturing(&self) -> bool {
        self.capture.is_some()
    }

    pub fn format(&self) -> Option<&AudioInputFormat> {
        self.capture.as_ref().map(|capture| &capture.format)
    }

    /// Frames waiting in the ring, at the device rate.
    pub fn available_frames(&self) -> usize {
        self.capture
            .as_ref()
            .map_or(0, |capture| capture.reader().available_frames())
    }

    /// Read whole frames into `out`, interleaved at the delivered channel
    /// count, and return how many were written. An idle input reads nothing.
    /// The read that finds the device gone closes the capture and returns
    /// `AudioError::DeviceLost` once.
    pub fn read(&mut self, out: &mut [f32]) -> Result<usize, AudioError> {
        if self.capture.as_ref().is_some_and(Capture::lost) {
            return Err(AudioError::DeviceLost(self.close_lost()));
        }
        Ok(self.capture.as_mut().map_or(0, |capture| capture.read(out)))
    }

    pub fn position(&self) -> AudioInputPosition {
        self.capture
            .as_ref()
            .map_or_else(AudioInputPosition::default, |capture| {
                capture.reader().position()
            })
    }

    pub fn diagnostics(&self) -> AudioInputDiagnostics {
        self.capture
            .as_ref()
            .map_or_else(AudioInputDiagnostics::default, |capture| {
                capture.reader().diagnostics()
            })
    }

    /// The host's message from the last lost device or failed permission
    /// poll, until the next start.
    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    fn close_lost(&mut self) -> String {
        self.retire_monitor();
        let message = self
            .capture
            .take()
            .and_then(|capture| capture.error())
            .unwrap_or_else(|| "input stream stopped".to_string());
        self.error = Some(message.clone());
        self.lost_pending = true;
        message
    }

    /// Fill in what the browser reports about the device once its stream
    /// opens.
    #[cfg(target_arch = "wasm32")]
    fn refresh_format(&mut self) {
        if let Some(capture) = &mut self.capture
            && let Some(identity) = capture._owner.as_ref().and_then(web::Owner::take_identity)
        {
            capture.format.device_id = identity.device_id;
            capture.format.device_name = identity.label;
        }
    }

    /// Whether a capture closed on a lost device since the last call.
    pub(crate) fn take_lost(&mut self) -> bool {
        if self.capture.as_ref().is_some_and(Capture::lost) {
            self.close_lost();
        }
        std::mem::take(&mut self.lost_pending)
    }

    #[cfg(test)]
    pub(crate) fn with_capture(
        reader: CaptureReader,
        format: AudioInputFormat,
    ) -> Result<Self, AudioError> {
        let converter = Converter::between(&format)?;
        let shared = Arc::clone(reader.shared());
        let mut input = Self::new();
        input.capture = Some(Capture {
            _owner: None,
            reader: Mutex::new(reader),
            shared,
            converter,
            format,
            monitor: None,
        });
        Ok(input)
    }

    #[cfg(test)]
    fn permission_host(&mut self) -> &mut Permission {
        &mut self.permission
    }
}

/// Turn a lost device into one `AudioNotice::InputDeviceLost`, a changed
/// permission into one `AudioNotice::InputPermission`, and let go of monitor
/// voices the mixer has finished with.
pub(crate) fn audio_input_watch(
    input: Option<ResMut<'_, AudioInput>>,
    mut notices: EventWriter<'_, AudioNotice>,
) {
    if let Some(mut input) = input {
        #[cfg(target_arch = "wasm32")]
        input.refresh_format();
        input.reap_monitor();
        if input.take_lost() {
            notices.send(AudioNotice::InputDeviceLost);
        }
        if let Some(state) = input.take_permission_change() {
            notices.send(AudioNotice::InputPermission(state));
        }
    }
}

#[cfg(test)]
#[path = "tests/input/mod.rs"]
mod tests;
