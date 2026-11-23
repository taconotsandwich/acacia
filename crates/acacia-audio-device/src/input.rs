//! Microphone capture sessions and shared platform permission.

use crate::AudioNotice;
use crate::state::AudioClock;
use acacia_audio_core::AudioError;
use acacia_audio_mixer::clock::dsp_clock::DspClockInternal;
use acacia_audio_mixer::input::AudioInputOptionsInternal;
use acacia_audio_mixer::input::AudioInputProcessingOptionsInternal;
use acacia_audio_mixer::input::ring::{CaptureReader, CaptureShared};
use acacia_audio_mixer::voice::stream::StreamingVoiceProducer;
use acacia_audio_mixer::voice::stream::StreamingVoiceProducerInternal;
use acacia_ecs::{EventWriter, ResMut};
use convert::Converter;
use monitor::Monitor;
use permission::Permission;
use session::{RetiredMonitors, SessionState};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

pub use acacia_audio_mixer::input::types::{
    AudioInputDiagnostics, AudioInputFormat, AudioInputOptions, AudioInputPosition,
};
pub use monitor::AudioInputMonitorOptions;
pub use permission::AudioInputPermission;
#[cfg(all(not(test), target_os = "android"))]
pub use permission::set_android_activity;
pub use session::{AudioInputSession, AudioInputSessionId};

#[cfg(all(target_os = "android", not(test)))]
#[cfg(feature = "test-support")]
pub mod android;

#[cfg(all(target_os = "android", not(test)))]
#[cfg(not(feature = "test-support"))]
mod android;

#[cfg(feature = "test-support")]
pub mod convert;

#[cfg(not(feature = "test-support"))]
mod convert;

pub mod inspection;
pub use inspection::{AudioInputInspection, AudioInputSessionInspection};

pub use acacia_audio_mixer::input::drift::{AudioInputDriftOptions, AudioInputDriftStatus};

#[cfg(any(
    target_os = "android",
    all(any(test, feature = "test-support"), not(target_arch = "wasm32"))
))]
#[path = "input/android/recovery.rs"]
#[cfg(feature = "test-support")]
pub mod android_recovery;

#[cfg(any(
    target_os = "android",
    all(any(test, feature = "test-support"), not(target_arch = "wasm32"))
))]
#[path = "input/android/recovery.rs"]
#[cfg(not(feature = "test-support"))]
mod android_recovery;

#[cfg(target_os = "ios")]
#[cfg(feature = "test-support")]
pub mod ios;

#[cfg(target_os = "ios")]
#[cfg(not(feature = "test-support"))]
pub(crate) mod ios;

#[cfg(feature = "test-support")]
pub mod monitor;

#[cfg(not(feature = "test-support"))]
mod monitor;

#[cfg(all(not(target_arch = "wasm32"), any(not(target_os = "android"), test)))]
#[cfg(feature = "test-support")]
pub mod native;

#[cfg(all(not(target_arch = "wasm32"), any(not(target_os = "android"), test)))]
#[cfg(not(feature = "test-support"))]
mod native;
#[cfg(target_os = "ios")]
pub(crate) use native::shared;

#[cfg(feature = "test-support")]
pub mod permission;

#[cfg(not(feature = "test-support"))]
mod permission;

#[cfg(feature = "test-support")]
pub mod processing;

#[cfg(not(feature = "test-support"))]
pub(crate) mod processing;
pub use processing::{
    AudioInputProcessingCapabilities, AudioInputProcessingMode, AudioInputProcessingOptions,
    AudioInputProcessingState, AudioInputProcessingStatus,
};

#[cfg(feature = "test-support")]
pub mod session;

#[cfg(not(feature = "test-support"))]
mod session;
#[cfg(any(test, feature = "test-support"))]
pub mod testing;

pub use acacia_audio_mixer::input::timestamp::{AudioPcmRead, AudioTimestampSource};

#[cfg(target_arch = "wasm32")]
#[cfg(feature = "test-support")]
pub mod web;

#[cfg(target_arch = "wasm32")]
#[cfg(not(feature = "test-support"))]
mod web;
#[cfg(all(target_os = "android", not(test)))]
use android as backend;
#[cfg(all(not(target_arch = "wasm32"), any(not(target_os = "android"), test)))]
use native as backend;
#[cfg(target_arch = "wasm32")]
use web as backend;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) const MAX_CHANNELS: u16 = acacia_audio_core::MAX_AUDIO_CHANNELS as u16;

use acacia_audio_mixer::input::DeviceFormat;
test_access! {

struct Opened {
    owner: backend::Owner,
    reader: CaptureReader,
    device: DeviceFormat,
}
}

test_access! {

struct Capture {
    /// Keeps the device stream alive; tests run without one.
    _owner: Option<backend::Owner>,
    /// The session mutex owns all consumer access; the device callback
    /// writes through its separate lock-free producer.
    reader: CaptureReader,
    shared: Arc<CaptureShared>,
    converter: Option<Converter>,
    format: AudioInputFormat,
    monitor: Option<Monitor>,
}
}

impl Capture {
    fn reader(&self) -> &CaptureReader {
        &self.reader
    }

    fn lost(&self) -> bool {
        self.shared.lost()
    }

    fn error(&self) -> Option<String> {
        self.shared.error()
    }

    fn read(&mut self, out: &mut [f32]) -> AudioPcmRead {
        let reader = &mut self.reader;
        match &mut self.converter {
            Some(converter) => converter.read(reader, out),
            None => reader.pop_frames(out),
        }
    }
}

pub struct AudioInput {
    #[cfg(feature = "test-support")]
    pub sessions: Vec<(AudioInputSessionId, Weak<Mutex<SessionState>>)>,
    #[cfg(not(feature = "test-support"))]
    sessions: Vec<(AudioInputSessionId, Weak<Mutex<SessionState>>)>,
    #[cfg(feature = "test-support")]
    pub retired: RetiredMonitors,
    #[cfg(not(feature = "test-support"))]
    retired: RetiredMonitors,
    #[cfg(feature = "ffi")]
    managed: std::collections::BTreeMap<AudioInputSessionId, AudioInputSession>,
    error: Option<String>,
    permission: Permission,
    permission_state: AudioInputPermission,
    permission_notified: AudioInputPermission,
    #[cfg(any(test, feature = "test-support"))]
    microphone: Option<testing::SyntheticMicrophone>,
}

impl acacia_ecs::Resource for AudioInput {}
impl Default for AudioInput {
    fn default() -> Self {
        Self::new()
    }
}
impl AudioInput {
    pub fn processing_capabilities() -> Result<AudioInputProcessingCapabilities, AudioError> {
        processing::capabilities()
    }

    // Permission carries state on Apple, Android and the web.
    #[allow(clippy::default_constructed_unit_structs)]
    pub fn new() -> Self {
        let mut input = Self {
            sessions: Vec::new(),
            retired: Arc::default(),
            #[cfg(feature = "ffi")]
            managed: Default::default(),
            error: None,
            permission: Default::default(),
            permission_state: AudioInputPermission::Undetermined,
            permission_notified: AudioInputPermission::Undetermined,
            #[cfg(any(test, feature = "test-support"))]
            microphone: None,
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
        self.error = None;
        let outcome = self.ask_permission();
        self.refresh_permission();
        outcome
    }

    fn ask_permission(&mut self) -> Result<(), AudioError> {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(microphone) = &self.microphone {
            return microphone.request();
        }
        self.permission.request()
    }

    fn poll_permission(&mut self) -> Result<AudioInputPermission, String> {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(microphone) = &self.microphone {
            return microphone.poll();
        }
        self.permission.poll()
    }

    fn refresh_permission(&mut self) {
        match self.poll_permission() {
            Ok(state) => self.permission_state = state,
            Err(message) => {
                self.permission_state = AudioInputPermission::Undetermined;
                self.error = Some(message);
            }
        }
    }
    test_access! {

        /// Whether the permission changed since the last notice.
        pub(crate) fn take_permission_change(&mut self) -> Option<AudioInputPermission> {
            self.refresh_permission();
            (self.permission_state != self.permission_notified).then(|| {
                self.permission_notified = self.permission_state;
                self.permission_state
            })
        }
    }

    /// Open an independent capture. Dropping the returned session closes its
    /// device; opening another session leaves existing captures running.
    pub fn open(
        &mut self,
        options: &AudioInputOptions,
        clock: &AudioClock,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<AudioInputSession, AudioError> {
        options.validate()?;
        if clock.0.manual_output() && !self.runs_beside_a_manual_render() {
            return Err(AudioError::InvalidParameter {
                name: "output_mode",
                reason: "live input cannot start during manual rendering",
            });
        }
        options
            .processing
            .validate_capabilities(Self::processing_capabilities()?)?;
        self.refresh_permission();
        if self.permission_state != AudioInputPermission::Granted {
            return Err(AudioError::InputPermission(self.permission_state));
        }
        let sample_rate = options.sample_rate.unwrap_or_else(|| clock.0.sample_rate());
        let (owner, reader, device) = self.open_device(options, clock, sample_rate, memory)?;
        let capture_channels = options.capture_channels(device.channels)?;
        let format = AudioInputFormat {
            buffering: device.buffering,
            channels: if options.channels == 0 {
                capture_channels
            } else {
                options.channels
            },
            sample_rate,
            device_id: device.id,
            device_name: device.name,
            device_sample_rate: device.sample_rate,
            device_channels: device.channels,
            capture_sample_rate: device.sample_rate,
            capture_channels,
        };
        let session = AudioInputSession::new(
            SessionState::from_capture(owner, reader, format)?,
            Arc::clone(&self.retired),
        );
        self.track(&session);
        Ok(session)
    }

    fn open_device(
        &self,
        options: &AudioInputOptions,
        clock: &AudioClock,
        sample_rate: u32,
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<(Option<backend::Owner>, CaptureReader, DeviceFormat), AudioError> {
        #[cfg(any(test, feature = "test-support"))]
        if let Some(microphone) = &self.microphone {
            let (reader, device) = microphone.open(options, memory)?;
            return Ok((None, reader, device));
        }
        let opened = backend::open(options, Arc::clone(&clock.0), sample_rate, memory)?;
        Ok((Some(opened.owner), opened.reader, opened.device))
    }

    /// A real device keeps to real time, and a test's microphone to the test.
    fn runs_beside_a_manual_render(&self) -> bool {
        #[cfg(any(test, feature = "test-support"))]
        {
            self.microphone.is_some()
        }
        #[cfg(not(any(test, feature = "test-support")))]
        {
            false
        }
    }

    /// Answer for the platform and open `microphone` in place of a device, from
    /// now on. Everything else about a session stays the real path.
    #[cfg(any(test, feature = "test-support"))]
    pub fn attach_microphone(&mut self, microphone: testing::SyntheticMicrophone) {
        self.microphone = Some(microphone);
        self.refresh_permission();
    }
    test_access! {

        fn track(&mut self, session: &AudioInputSession) {
            self.sessions
                .retain(|(_, session)| session.strong_count() > 0);
            self.sessions
                .push((session.id(), Arc::downgrade(&session.state)));
        }
    }

    pub fn error(&self) -> Option<&str> {
        self.error.as_deref()
    }

    pub fn close_all(&mut self) {
        for (_, session) in &self.sessions {
            if let Some(state) = session.upgrade() {
                state.lock().unwrap_or_else(PoisonError::into_inner).stop();
            }
        }
    }
    test_access! {

        #[cfg(feature = "ffi")]
        pub(crate) fn retain_managed(&mut self, mut session: AudioInputSession) -> AudioInputSessionId {
            let id = session.id();
            session.retired = Arc::clone(&self.retired);
            self.managed.insert(id, session);
            id
        }
    }

    test_access! {
        #[cfg(feature = "ffi")]
        pub(crate) fn managed_session(
            &self,
            id: AudioInputSessionId,
        ) -> Result<&AudioInputSession, AudioError> {
            self.managed.get(&id).ok_or(AudioError::InvalidParameter {
                name: "input session",
                reason: "unknown or released session",
            })
        }
    }

    #[cfg(feature = "ffi")]
    pub(crate) fn managed_session_mut(
        &mut self,
        id: AudioInputSessionId,
    ) -> Result<&mut AudioInputSession, AudioError> {
        self.managed
            .get_mut(&id)
            .ok_or(AudioError::InvalidParameter {
                name: "input session",
                reason: "unknown or released session",
            })
    }
    #[cfg(feature = "ffi")]
    pub(crate) fn release_managed(&mut self, id: AudioInputSessionId) -> Result<(), AudioError> {
        self.managed
            .remove(&id)
            .ok_or(AudioError::InvalidParameter {
                name: "input session",
                reason: "unknown or released session",
            })?;
        Ok(())
    }
    test_access! {

        #[cfg(any(test,feature="test-support"))]
        fn permission_host(&mut self) -> &mut Permission {
            &mut self.permission
        }
    }
}

impl Drop for AudioInput {
    fn drop(&mut self) {
        self.close_all();
    }
}

pub fn audio_input_watch(
    input: Option<ResMut<'_, AudioInput>>,
    mut notices: EventWriter<'_, AudioNotice>,
) {
    if let Some(mut input) = input {
        input.sessions.retain(|(id, session)| {
            let Some(session) = session.upgrade() else {
                return false;
            };
            let mut session = session.lock().unwrap_or_else(PoisonError::into_inner);
            #[cfg(target_arch = "wasm32")]
            session.refresh_format();
            session.reap_monitor();
            if session.take_lost() {
                notices.send(AudioNotice::InputDeviceLost { session: *id });
            }
            true
        });
        input
            .retired
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .retain(|producer| !producer.consumer_released());
        if let Some(state) = input.take_permission_change() {
            notices.send(AudioNotice::InputPermission(state));
        }
    }
}

#[cfg(all(not(target_arch = "wasm32"), any(test, feature = "test-support")))]
#[path = "input/web/storage.rs"]
pub mod web_storage;

#[cfg(test)]
#[path = "tests/input_sessions.rs"]
mod session_tests;
