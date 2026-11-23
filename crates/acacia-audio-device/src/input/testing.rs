//! A microphone for tests. A session opened over it is a real
//! [`AudioInputSession`](super::AudioInputSession): only the device stream and
//! the platform's permission answer are the test's, and everything after them
//! is the code a game runs.

use acacia_audio_mixer::input::AudioInputOptionsInternal;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use acacia_audio_core::AudioInputPermission;
use acacia_audio_core::{AudioError, AudioMemory};
use acacia_audio_mixer::clock::DspClock;
use acacia_audio_mixer::input::types::AudioInputOptions;

use super::DeviceFormat;
use super::permission::fake::Permission;
use acacia_audio_mixer::input::ring::{CaptureReader, CaptureWriter, capture_ring};

/// The device a [`SyntheticMicrophone`] opens as.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntheticDevice {
    pub id: String,
    pub name: String,
    pub channels: u16,
    pub sample_rate: u32,
}

impl Default for SyntheticDevice {
    fn default() -> Self {
        Self {
            id: "test:microphone".to_owned(),
            name: "Test Microphone".to_owned(),
            channels: 1,
            sample_rate: 48_000,
        }
    }
}

struct Script {
    device: SyntheticDevice,
    permission: Permission,
    refusal: Option<(&'static str, &'static str)>,
    opened: Vec<AudioInputOptions>,
    writer: Option<CaptureWriter>,
}

/// Given to [`AudioInput::attach_microphone`](super::AudioInput::attach_microphone),
/// it answers for the platform and opens in place of a device. Clones are the same
/// microphone, so a test keeps one to speak into.
#[derive(Clone)]
pub struct SyntheticMicrophone(Arc<Mutex<Script>>);

impl SyntheticMicrophone {
    pub fn new(permission: AudioInputPermission) -> Self {
        Self::on_device(permission, SyntheticDevice::default())
    }

    pub fn on_device(permission: AudioInputPermission, device: SyntheticDevice) -> Self {
        let microphone = Self(Arc::new(Mutex::new(Script {
            device,
            permission: Permission::default(),
            refusal: None,
            opened: Vec::new(),
            writer: None,
        })));
        microphone.answer(permission);
        microphone
    }

    fn lock(&self) -> MutexGuard<'_, Script> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What the platform holds from now on, as if the user had just answered or
    /// changed it in the system settings.
    pub fn answer(&self, permission: AudioInputPermission) {
        self.lock().permission.answer(permission);
    }

    /// How many times the user was asked.
    pub fn requests(&self) -> u32 {
        self.lock().permission.requests()
    }

    /// Fail every open from now on, as a busy or broken device does.
    pub fn refuse(&self, name: &'static str, reason: &'static str) {
        self.lock().refusal = Some((name, reason));
    }

    /// What each open asked for, refused ones too.
    pub fn opened(&self) -> Vec<AudioInputOptions> {
        self.lock().opened.clone()
    }

    /// Whether a session still reads from the last capture opened.
    pub fn is_open(&self) -> bool {
        self.lock()
            .writer
            .as_ref()
            .is_some_and(|writer| !writer.abandoned())
    }

    /// Deliver a block from the device, interleaved at the capture width. With
    /// `AudioInputOptions::source_channel` set that is the selected channel alone.
    pub fn speak(&self, block: &[f32]) {
        if let Some(writer) = &mut self.lock().writer {
            writer.write(block);
        }
    }

    /// The device goes away. The session finds out when it next looks.
    pub fn lose(&self, reason: &str) {
        if let Some(writer) = &self.lock().writer {
            writer.shared().report_lost(reason.to_owned());
        }
    }

    pub(super) fn poll(&self) -> Result<AudioInputPermission, String> {
        self.lock().permission.poll()
    }

    pub(super) fn request(&self) -> Result<(), AudioError> {
        self.lock().permission.request()
    }

    /// The ring stamps with a clock of its own, as a device keeps its own time. A
    /// capture on the output clock stands still during a manual render, which is
    /// how a test renders.
    pub(super) fn open(
        &self,
        options: &AudioInputOptions,
        memory: &AudioMemory,
    ) -> Result<(CaptureReader, DeviceFormat), AudioError> {
        let mut script = self.lock();
        script.opened.push(options.clone());
        if let Some((name, reason)) = script.refusal {
            return Err(AudioError::InvalidParameter { name, reason });
        }
        let device = script.device.clone();
        let (writer, reader) = capture_ring(
            options.capacity_frames(device.sample_rate)?,
            usize::from(options.capture_channels(device.channels)?),
            device.sample_rate,
            Arc::new(DspClock::new(device.sample_rate)),
            memory,
        )?;
        script.writer = Some(writer);
        Ok((
            reader,
            DeviceFormat {
                buffering: Default::default(),
                id: device.id,
                name: device.name,
                channels: device.channels,
                sample_rate: device.sample_rate,
            },
        ))
    }
}
