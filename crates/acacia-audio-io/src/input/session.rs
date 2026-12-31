use super::*;
use crate::engine::lock_input_session;
use acacia_audio_mixer::{
    input::processing::AudioInputProcessingStatus, input::types::AudioInputDiagnostics, input::types::AudioInputFormat,
    input::types::AudioInputPosition,
};
use acacia_audio_pcm::AudioPcmRead;
use acacia_audio_voice::drift::AudioInputDriftStatus;
use std::sync::atomic::{AtomicU64, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize)]
pub struct AudioInputSessionId(pub u64);
pub type RetiredMonitors = Arc<Mutex<Vec<StreamingVoiceProducer>>>;

pub struct AudioInputSession {
    id: AudioInputSessionId,
    #[cfg(feature = "test-support")]
    pub state: Arc<Mutex<SessionState>>,
    #[cfg(not(feature = "test-support"))]
    pub(crate) state: Arc<Mutex<SessionState>>,
    #[cfg(feature = "test-support")]
    pub retired: RetiredMonitors,
    #[cfg(not(feature = "test-support"))]
    pub(crate) retired: RetiredMonitors,
}

impl std::fmt::Debug for AudioInputSession {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("AudioInputSession")
            .field("id", &self.id)
            .finish_non_exhaustive()
    }
}

impl AudioInputSession {
    pub fn new(state: SessionState, retired: RetiredMonitors) -> Self {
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

    pub fn id(&self) -> AudioInputSessionId {
        self.id
    }
    pub fn stop(&mut self) {
        lock_input_session(self).stop();
    }
    pub fn is_capturing(&self) -> bool {
        lock_input_session(self).is_capturing()
    }
    /// Live delivery is suspended during manual rendering or an OS audio
    /// interruption. The session stays open and queued PCM remains readable.
    pub fn is_suspended(&self) -> bool {
        lock_input_session(self).is_suspended()
    }
    pub fn format(&self) -> Option<AudioInputFormat> {
        lock_input_session(self).format()
    }
    pub fn available_frames(&self) -> usize {
        lock_input_session(self).available_frames()
    }
    /// Read a continuous span and its first-frame timestamp. The span can
    /// be shorter than `out`; call again to drain subsequent device blocks.
    pub fn read(&mut self, out: &mut [f32]) -> Result<AudioPcmRead, AudioError> {
        lock_input_session(self).read(out)
    }
    pub fn position(&self) -> AudioInputPosition {
        lock_input_session(self).position()
    }
    pub fn diagnostics(&self) -> AudioInputDiagnostics {
        lock_input_session(self).diagnostics()
    }
    /// Subscribe at the stable capture format, before the main reader's
    /// conversion. Reads and overflow are independent of other readers.
    pub fn subscribe_pcm(
        &self,
        options: acacia_audio_pcm::AudioPcmOptions,
    ) -> Result<acacia_audio_pcm::AudioPcmSubscription, AudioError> {
        self.attach_pcm(|format, clock, memory| acacia_audio_pcm::subscribe(format, clock, options, memory))
    }

    /// Record PCM at the stable capture format independently of reads and monitoring.
    pub fn start_recording(
        &self,
        options: acacia_audio_pcm::recording::AudioRecordingOptions,
    ) -> Result<acacia_audio_pcm::recording::AudioRecording, AudioError> {
        self.attach_pcm(|format, _clock, memory| acacia_audio_pcm::recording::start(format, options, None, memory))
    }

    /// Record stable-format input into a new WAV and timestamp sidecar.
    /// Disk work is independent of game-frame pumping, reads and monitoring.
    #[cfg(feature = "wav")]
    pub fn start_file_recording(
        &self,
        path: impl AsRef<std::path::Path>,
        options: acacia_audio_pcm::file_recording::AudioFileRecordingOptions,
    ) -> Result<acacia_audio_pcm::file_recording::AudioFileRecording, AudioError> {
        self.attach_pcm(|format, clock, memory| {
            acacia_audio_pcm::file_recording::start(path.as_ref(), format, clock, options, memory)
        })
    }

    fn attach_pcm<T>(
        &self,
        create: impl FnOnce(
            acacia_audio_pcm::AudioPcmFormat,
            Arc<acacia_audio_clock::DspClock>,
            Option<&acacia_audio_core::AudioMemory>,
        ) -> Result<(acacia_audio_pcm::Tap, T), AudioError>,
    ) -> Result<T, AudioError> {
        let state = lock_input_session(self);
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
        lock_input_session(self).processing_status()
    }
    pub fn error(&self) -> Option<String> {
        lock_input_session(self).error().map(str::to_owned)
    }
    /// Play the microphone on a bus and return the voice, which `Audio`
    /// controls like any other: volume, pan, pause, stop. A running monitor
    /// is replaced. The voice ends on its own when the capture stops or the
    /// device is lost.
    pub fn monitor(
        &mut self,
        audio: &mut impl MonitorHost,
        options: &AudioInputMonitorOptions,
    ) -> Result<acacia_audio_core::AudioVoiceId, AudioError> {
        lock_input_session(self).monitor(audio, options)
    }
    /// Stop the monitor voice behind `fade`. The capture keeps running.
    pub fn stop_monitor(
        &mut self,
        audio: &mut impl MonitorHost,
        fade: acacia_audio_clock::AudioFade,
    ) -> Result<(), AudioError> {
        lock_input_session(self).stop_monitor(audio, fade)
    }
    pub fn monitor_voice(&self) -> Option<acacia_audio_core::AudioVoiceId> {
        lock_input_session(self).monitor_voice()
    }

    pub fn monitor_drift(&self) -> Option<AudioInputDriftStatus> {
        lock_input_session(self).monitor_drift()
    }
    #[cfg(any(test, feature = "test-support"))]
    pub fn with_capture(reader: CaptureReader, format: AudioInputFormat) -> Result<Self, AudioError> {
        Ok(Self::new(
            SessionState::from_capture(None, reader, format)?,
            Arc::default(),
        ))
    }
}

impl SessionState {
    pub(super) fn processing_status(&self) -> Option<AudioInputProcessingStatus> {
        let capture = self.capture.as_ref()?;
        #[cfg(target_arch = "wasm32")]
        {
            Some(
                capture
                    ._owner
                    .as_ref()
                    .map_or_else(AudioInputProcessingStatus::default, web::Owner::processing_status),
            )
        }
        #[cfg(all(target_os = "android", not(test)))]
        {
            Some(
                capture
                    ._owner
                    .as_ref()
                    .map_or_else(AudioInputProcessingStatus::default, android::Owner::processing_status),
            )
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
        let mut state = lock_input_session(self);
        state.stop();
        self.retired
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .append(&mut state.retired);
    }
}
pub struct SessionState {
    pub(super) capture: Option<Capture>,
    #[cfg(feature = "test-support")]
    pub retired: Vec<StreamingVoiceProducer>,
    #[cfg(not(feature = "test-support"))]
    pub(super) retired: Vec<StreamingVoiceProducer>,
    error: Option<String>,
    lost_pending: bool,
}

impl SessionState {
    pub fn from_capture(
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
        self.capture.as_ref().is_some_and(|capture| capture.shared.suspended())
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
            .map_or_else(AudioInputPosition::default, |capture| capture.reader().position())
    }

    /// What the capture and its monitor voice lost since the start; all zero
    /// while the input is idle.
    pub fn diagnostics(&self) -> AudioInputDiagnostics {
        self.capture
            .as_ref()
            .map_or_else(AudioInputDiagnostics::default, |capture| capture.reader().diagnostics())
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
    pub(crate) fn refresh_format(&mut self) {
        if let Some(capture) = &mut self.capture
            && let Some(identity) = capture._owner.as_ref().and_then(web::Owner::take_identity)
        {
            capture.format.device_id = identity.device_id;
            capture.format.device_name = identity.label;
        }
    }
    /// Whether a capture closed on a lost device since the last call.
    pub fn take_lost(&mut self) -> bool {
        if let Some(capture) = &self.capture {
            capture.shared.drain_subscriptions();
        }
        if self.capture.as_ref().is_some_and(Capture::lost) {
            self.close_lost();
        }
        std::mem::take(&mut self.lost_pending)
    }
}
