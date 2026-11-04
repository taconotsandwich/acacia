//! The microphone side of the runtime, cut down to what the rig asks of it. A
//! real capture needs a device and the platform's answer, which a test cannot
//! ask for, so a test brings its own of both.

use std::path::Path;

use acacia_app::App;
use acacia_audio::{
    AudioClock, AudioDeviceInfo, AudioDevices, AudioError, AudioFileRecording,
    AudioFileRecordingOptions, AudioFileRecordingStatus, AudioInput, AudioInputDiagnostics,
    AudioInputFormat, AudioInputMonitorOptions, AudioInputOptions, AudioInputPermission,
    AudioInputPosition, AudioInputProcessingCapabilities, AudioInputProcessingStatus,
    AudioInputSession, AudioState, Fade, VoiceId,
};

pub trait InputBackend {
    fn permission(&self, app: &App) -> AudioInputPermission;
    fn request_permission(&mut self, app: &mut App) -> Result<(), AudioError>;
    fn capabilities(&self) -> Result<AudioInputProcessingCapabilities, AudioError>;
    fn inputs(&self) -> Result<Vec<AudioDeviceInfo>, AudioError>;
    fn open(
        &mut self,
        app: &mut App,
        options: &AudioInputOptions,
    ) -> Result<Box<dyn InputCapture>, AudioError>;
}

/// An open capture. Whichever way it ends, `is_capturing` turns false.
pub trait InputCapture {
    fn is_capturing(&self) -> bool;
    fn is_suspended(&self) -> bool;
    fn format(&self) -> Option<AudioInputFormat>;
    fn position(&self) -> AudioInputPosition;
    fn diagnostics(&self) -> AudioInputDiagnostics;
    fn processing_status(&self) -> Option<AudioInputProcessingStatus>;
    fn error(&self) -> Option<String>;
    fn monitor(
        &mut self,
        audio: &mut AudioState,
        options: &AudioInputMonitorOptions,
    ) -> Result<VoiceId, AudioError>;
    fn stop_monitor(&mut self, audio: &mut AudioState) -> Result<(), AudioError>;
    fn monitor_voice(&self) -> Option<VoiceId>;
    /// Write what comes in to a new file at `file`, apart from reads and monitoring.
    fn record(
        &mut self,
        file: &Path,
        options: AudioFileRecordingOptions,
    ) -> Result<Box<dyn InputRecording>, AudioError>;
    fn stop(&mut self);
}

/// A file being written from an open capture.
pub trait InputRecording {
    fn status(&self) -> AudioFileRecordingStatus;
    /// Close the file, and say where the recording ended.
    fn finish(self: Box<Self>) -> AudioFileRecordingStatus;
}

impl InputRecording for AudioFileRecording {
    fn status(&self) -> AudioFileRecordingStatus {
        AudioFileRecording::status(self)
    }

    fn finish(self: Box<Self>) -> AudioFileRecordingStatus {
        AudioFileRecording::finish(*self)
    }
}

/// The real thing, through the engine's own `AudioInput`, whose frame notices a
/// lost device.
pub struct LiveInput;

impl InputBackend for LiveInput {
    fn permission(&self, app: &App) -> AudioInputPermission {
        app.world.resource::<AudioInput>().permission()
    }

    fn request_permission(&mut self, app: &mut App) -> Result<(), AudioError> {
        app.world.resource_mut::<AudioInput>().request_permission()
    }

    fn capabilities(&self) -> Result<AudioInputProcessingCapabilities, AudioError> {
        AudioInput::processing_capabilities()
    }

    fn inputs(&self) -> Result<Vec<AudioDeviceInfo>, AudioError> {
        let mut devices = AudioDevices::enumerate()?;
        devices.retain(|device| device.kind == acacia_audio::AudioDeviceKind::Input);
        Ok(devices)
    }

    fn open(
        &mut self,
        app: &mut App,
        options: &AudioInputOptions,
    ) -> Result<Box<dyn InputCapture>, AudioError> {
        let memory = app.world.resource::<AudioState>().memory();
        let clock = AudioClock(app.world.resource::<AudioClock>().0.clone());
        let session = app
            .world
            .resource_mut::<AudioInput>()
            .open(options, &clock, &memory)?;
        Ok(Box::new(session))
    }
}

impl InputCapture for AudioInputSession {
    fn is_capturing(&self) -> bool {
        AudioInputSession::is_capturing(self)
    }

    fn is_suspended(&self) -> bool {
        AudioInputSession::is_suspended(self)
    }

    fn format(&self) -> Option<AudioInputFormat> {
        AudioInputSession::format(self)
    }

    fn position(&self) -> AudioInputPosition {
        AudioInputSession::position(self)
    }

    fn diagnostics(&self) -> AudioInputDiagnostics {
        AudioInputSession::diagnostics(self)
    }

    fn processing_status(&self) -> Option<AudioInputProcessingStatus> {
        AudioInputSession::processing_status(self)
    }

    fn error(&self) -> Option<String> {
        AudioInputSession::error(self)
    }

    fn monitor(
        &mut self,
        audio: &mut AudioState,
        options: &AudioInputMonitorOptions,
    ) -> Result<VoiceId, AudioError> {
        AudioInputSession::monitor(self, audio, options)
    }

    fn stop_monitor(&mut self, audio: &mut AudioState) -> Result<(), AudioError> {
        AudioInputSession::stop_monitor(self, audio, Fade::NONE)
    }

    fn monitor_voice(&self) -> Option<VoiceId> {
        AudioInputSession::monitor_voice(self)
    }

    fn record(
        &mut self,
        file: &Path,
        options: AudioFileRecordingOptions,
    ) -> Result<Box<dyn InputRecording>, AudioError> {
        Ok(Box::new(AudioInputSession::start_file_recording(
            self, file, options,
        )?))
    }

    fn stop(&mut self) {
        AudioInputSession::stop(self);
    }
}
