use super::*;
use acacia_audio_mixer::{
    input::drift::AudioInputDriftStatus, input::processing::AudioInputProcessingStatus,
    input::timestamp::AudioPcmRead, input::types::AudioInputDiagnostics,
    input::types::AudioInputFormat, input::types::AudioInputPosition,
};
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct AudioInputSessionId(pub u64);
test_access! {

pub(super) type RetiredMonitors = Arc<Mutex<Vec<StreamingVoiceProducer>>>;
}

pub struct AudioInputSession {
    id: AudioInputSessionId,
    #[cfg(feature = "test-support")]
    pub state: Arc<Mutex<SessionState>>,
    #[cfg(not(feature = "test-support"))]
    pub(super) state: Arc<Mutex<SessionState>>,
    #[cfg(feature = "test-support")]
    pub retired: RetiredMonitors,
    #[cfg(not(feature = "test-support"))]
    pub(super) retired: RetiredMonitors,
}

impl std::fmt::Debug for AudioInputSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioInputSession")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl AudioInputSession {
    test_access! {
        pub(super) fn new(state: SessionState, retired: RetiredMonitors) -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(1);
            let id = NEXT
                .try_update(Ordering::Relaxed, Ordering::Relaxed, |n| n.checked_add(1))
                .expect("audio input session identity space exhausted");
            Self {
                id: AudioInputSessionId(id),
                state: Arc::new(Mutex::new(state)),
                retired,
            }
        }
    }

    pub fn id(&self) -> AudioInputSessionId {
        self.id
    }
    test_access! {
        pub(super) fn lock(&self) -> MutexGuard<'_, SessionState> {
            self.state.lock().unwrap_or_else(PoisonError::into_inner)
        }
    }

    pub fn stop(&mut self) {
        self.lock().stop();
    }
    pub fn is_capturing(&self) -> bool {
        self.lock().is_capturing()
    }
    /// Live delivery is suspended during manual rendering or an OS audio
    /// interruption. The session stays open and queued PCM remains readable.
    pub fn is_suspended(&self) -> bool {
        self.lock().is_suspended()
    }
    pub fn format(&self) -> Option<AudioInputFormat> {
        self.lock().format()
    }
    pub fn available_frames(&self) -> usize {
        self.lock().available_frames()
    }
    /// Read a continuous span and its first-frame timestamp. The span can
    /// be shorter than `out`; call again to drain subsequent device blocks.
    pub fn read(&mut self, out: &mut [f32]) -> Result<AudioPcmRead, AudioError> {
        self.lock().read(out)
    }
    pub fn position(&self) -> AudioInputPosition {
        self.lock().position()
    }
    pub fn diagnostics(&self) -> AudioInputDiagnostics {
        self.lock().diagnostics()
    }
    /// Subscribe at the stable capture format, before the main reader's
    /// conversion. Reads and overflow are independent of other readers.
    pub fn subscribe_pcm(
        &self,
        options: acacia_audio_mixer::pcm::AudioPcmOptions,
    ) -> Result<acacia_audio_mixer::pcm::AudioPcmSubscription, AudioError> {
        self.attach_pcm(|format, clock, memory| {
            acacia_audio_mixer::pcm::subscribe(format, clock, options, memory)
        })
    }

    /// Record PCM at the stable capture format independently of reads and monitoring.
    pub fn start_recording(
        &self,
        options: acacia_audio_mixer::pcm::recording::AudioRecordingOptions,
    ) -> Result<acacia_audio_mixer::pcm::recording::AudioRecording, AudioError> {
        self.attach_pcm(|format, _clock, memory| {
            acacia_audio_mixer::pcm::recording::start(format, options, None, memory)
        })
    }

    /// Record stable-format input into a new WAV and timestamp sidecar.
    /// Disk work is independent of game-frame pumping, reads and monitoring.
    #[cfg(feature = "wav")]
    pub fn start_file_recording(
        &self,
        path: impl AsRef<std::path::Path>,
        options: acacia_audio_mixer::pcm::file_recording::AudioFileRecordingOptions,
    ) -> Result<acacia_audio_mixer::pcm::file_recording::AudioFileRecording, AudioError> {
        self.attach_pcm(|format, clock, memory| {
            acacia_audio_mixer::pcm::file_recording::start(
                path.as_ref(),
                format,
                clock,
                options,
                memory,
            )
        })
    }

    fn attach_pcm<T>(
        &self,
        create: impl FnOnce(
            acacia_audio_mixer::pcm::AudioPcmFormat,
            Arc<acacia_audio_mixer::clock::DspClock>,
            Option<&acacia_audio_core::AudioMemory>,
        ) -> Result<(acacia_audio_mixer::pcm::Tap, T), AudioError>,
    ) -> Result<T, AudioError> {
        let state = self.lock();
        let capture = state
            .capture
            .as_ref()
            .filter(|capture| !capture.lost())
            .ok_or(AudioError::InvalidParameter {
                name: "input",
                reason: "capture is not running",
            })?;
        capture
            .shared
            .attach_pcm(|format, clock| create(format, clock, capture.shared.memory()))
    }

    pub fn processing_status(&self) -> Option<AudioInputProcessingStatus> {
        self.lock().processing_status()
    }
    pub fn error(&self) -> Option<String> {
        self.lock().error().map(str::to_owned)
    }
    pub fn monitor(
        &mut self,
        audio: &mut crate::AudioState,
        options: &AudioInputMonitorOptions,
    ) -> Result<acacia_audio_core::VoiceId, AudioError> {
        self.lock().monitor(audio, options)
    }
    pub fn stop_monitor(
        &mut self,
        audio: &mut crate::AudioState,
        fade: acacia_audio_mixer::voice::fade::Fade,
    ) -> Result<(), AudioError> {
        self.lock().stop_monitor(audio, fade)
    }
    pub fn monitor_voice(&self) -> Option<acacia_audio_core::VoiceId> {
        self.lock().monitor_voice()
    }

    pub fn monitor_drift(&self) -> Option<AudioInputDriftStatus> {
        self.lock().monitor_drift()
    }
    test_access! {

        #[cfg(any(test,feature="test-support"))]
        pub(super) fn with_capture(
            reader: CaptureReader,
            format: AudioInputFormat,
        ) -> Result<Self, AudioError> {
            Ok(Self::new(
                SessionState::from_capture(None, reader, format)?,
                Arc::default(),
            ))
        }
    }
}

impl SessionState {
    pub(super) fn processing_status(&self) -> Option<AudioInputProcessingStatus> {
        let capture = self.capture.as_ref()?;
        #[cfg(target_arch = "wasm32")]
        {
            Some(capture._owner.as_ref().map_or_else(
                AudioInputProcessingStatus::default,
                web::Owner::processing_status,
            ))
        }
        #[cfg(all(target_os = "android", not(test)))]
        {
            Some(capture._owner.as_ref().map_or_else(
                AudioInputProcessingStatus::default,
                android::Owner::processing_status,
            ))
        }
        #[cfg(target_os = "ios")]
        {
            let (mut status, remote) = capture.shared.processing_status();
            if remote {
                status.echo_cancellation = super::ios::processing::status().echo_cancellation;
            }
            Some(status)
        }
        #[cfg(all(
            not(target_arch = "wasm32"),
            not(target_os = "ios"),
            any(not(target_os = "android"), test)
        ))]
        {
            let _ = capture;
            Some(AudioInputProcessingStatus::default())
        }
    }
}

impl Drop for AudioInputSession {
    fn drop(&mut self) {
        let mut state = self.lock();
        state.stop();
        self.retired
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .append(&mut state.retired);
    }
}
test_access! {

pub(super) struct SessionState {
    pub(super) capture: Option<Capture>,
#[cfg(feature="test-support")]
    pub retired: Vec<StreamingVoiceProducer>,
#[cfg(not(feature="test-support"))]
    pub(super) retired: Vec<StreamingVoiceProducer>,
    error: Option<String>,
    lost_pending: bool,
}
}

impl SessionState {
    test_access! {
        pub(super) fn from_capture(
            owner: Option<backend::Owner>,
            reader: CaptureReader,
            format: AudioInputFormat,
        ) -> Result<Self, AudioError> {
            let converter = Converter::between(&format, reader.shared().memory())?;
            let shared = Arc::clone(reader.shared());
            Ok(Self {
                capture: Some(Capture {
                    _owner: owner,
                    reader,
                    shared,
                    converter,
                    format,
                    monitor: None,
                }),
                retired: Vec::new(),
                error: None,
                lost_pending: false,
            })
        }
    }

    /// Close the device. Frames still in the ring are gone; a monitor voice
    /// plays out what it has queued and ends.
    pub fn stop(&mut self) {
        self.retire_monitor();
        if let Some(capture) = &self.capture {
            capture.shared.finish_subscriptions();
        }
        self.capture = None;
    }

    pub fn is_capturing(&self) -> bool {
        self.capture.is_some()
    }

    pub fn is_suspended(&self) -> bool {
        self.capture
            .as_ref()
            .is_some_and(|capture| capture.shared.suspended())
    }

    pub fn format(&self) -> Option<AudioInputFormat> {
        self.capture.as_ref().map(|capture| {
            let mut format = capture.format.clone();
            capture.shared.apply_device_format(&mut format);
            format
        })
    }

    /// Frames waiting in the ring, at the stable capture rate.
    pub fn available_frames(&self) -> usize {
        self.capture
            .as_ref()
            .map_or(0, |capture| capture.reader().available_frames())
    }

    /// Read whole frames into `out`, interleaved at the delivered channel
    /// count, and return their first-frame timestamp. An idle input reads nothing.
    /// The read that finds the device gone closes the capture and returns
    /// `AudioError::DeviceLost` once.
    pub fn read(&mut self, out: &mut [f32]) -> Result<AudioPcmRead, AudioError> {
        if self.capture.as_ref().is_some_and(Capture::lost) {
            return Err(AudioError::DeviceLost(self.close_lost()));
        }
        if let Some(capture) = &self.capture {
            capture.shared.drain_subscriptions();
        }
        Ok(self
            .capture
            .as_mut()
            .map_or_else(AudioPcmRead::default, |capture| capture.read(out)))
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

    pub(super) fn close_lost(&mut self) -> String {
        self.retire_monitor();
        if let Some(capture) = &self.capture {
            capture.shared.finish_subscriptions();
        }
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
    pub(super) fn refresh_format(&mut self) {
        if let Some(capture) = &mut self.capture
            && let Some(identity) = capture._owner.as_ref().and_then(web::Owner::take_identity)
        {
            capture.format.device_id = identity.device_id;
            capture.format.device_name = identity.label;
        }
    }
    test_access! {

        /// Whether a capture closed on a lost device since the last call.
        pub(super) fn take_lost(&mut self) -> bool {
            if let Some(capture) = &self.capture {
                capture.shared.drain_subscriptions();
            }
            if self.capture.as_ref().is_some_and(Capture::lost) {
                self.close_lost();
            }
            std::mem::take(&mut self.lost_pending)
        }
    }
}
