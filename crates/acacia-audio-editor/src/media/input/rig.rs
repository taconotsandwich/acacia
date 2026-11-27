//! What the Audio Input window's thread holds.
//!
//! The rig is one engine with the project's mixer and at most one capture. Only
//! `InputCommand::Start` opens the microphone, and whatever ends a capture puts
//! the engine back as it was, which closes the output device too.

use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use acacia_app::App;
use acacia_audio::{
    AudioConfig, AudioDeviceInfo, AudioError, AudioFileRecording, AudioFileRecordingOptions,
    AudioFileRecordingStatus, AudioInputDiagnostics, AudioInputFormat, AudioInputMonitorOptions,
    AudioInputOptions, AudioInputPermission, AudioInputPosition, AudioInputProcessingCapabilities,
    AudioInputProcessingStatus, AudioInputSession, AudioMixer, AudioState, BusId, Fade, VoiceId,
    VoiceState,
};

use super::backend::InputBackend;
use crate::media::recording::take::{FinishedTake, discard};
use crate::media::worker::{Rig, Worker};
use acacia_audio_session_editor::catalog::load_mixer;
use acacia_audio_session_editor::output::PreviewOutput;

const GAME_HAS_OUTPUT: &str = "Input waits while the game plays.";

#[derive(Debug, Clone, PartialEq)]
pub(super) enum InputCommand {
    /// Read the mixer and the device list again.
    Refresh {
        mixer: String,
    },
    Ask,
    Start {
        options: AudioInputOptions,
        output: PreviewOutput,
    },
    Stop,
    Monitor(AudioInputMonitorOptions),
    StopMonitor,
    /// Write what comes in to a new file, to be called `name` in the project.
    Record {
        file: PathBuf,
        name: String,
        options: AudioFileRecordingOptions,
    },
    StopRecording,
    CancelRecording,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct InputStatus {
    pub permission: AudioInputPermission,
    pub capabilities: AudioInputProcessingCapabilities,
    pub inputs: Vec<AudioDeviceInfo>,
    pub buses: Vec<(BusId, String)>,
    pub capture: Option<CaptureStatus>,
    pub recording: Option<AudioFileRecordingStatus>,
    pub finished: Option<FinishedTake>,
    pub message: String,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct CaptureStatus {
    pub suspended: bool,
    pub format: Option<AudioInputFormat>,
    pub position: AudioInputPosition,
    pub diagnostics: AudioInputDiagnostics,
    pub processing: Option<AudioInputProcessingStatus>,
    pub monitor: Option<MonitorStatus>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct MonitorStatus {
    pub voice: VoiceId,
    pub bus: BusId,
    pub volume: f32,
}

/// A file being written, and what becomes of it.
struct InputTake {
    recording: AudioFileRecording,
    file: PathBuf,
    name: String,
}

pub(super) struct InputRig {
    backend: Box<dyn InputBackend>,
    playing: Arc<AtomicBool>,
    output: PreviewOutput,
    mixer: AudioConfig,
    app: App,
    capture: Option<AudioInputSession>,
    monitor: Option<MonitorStatus>,
    take: Option<InputTake>,
    finished: Option<FinishedTake>,
    serial: u64,
    capabilities: AudioInputProcessingCapabilities,
    inputs: Vec<AudioDeviceInfo>,
    message: String,
}

impl InputRig {
    pub(super) fn new(backend: Box<dyn InputBackend>, playing: Arc<AtomicBool>) -> Self {
        let output = PreviewOutput::Manual;
        let mixer = AudioConfig::default();
        let app = output.engine(mixer.clone());
        Self {
            backend,
            playing,
            output,
            mixer,
            app,
            capture: None,
            monitor: None,
            take: None,
            finished: None,
            serial: 0,
            capabilities: AudioInputProcessingCapabilities::default(),
            inputs: Vec::new(),
            message: String::new(),
        }
    }

    fn refresh(&mut self, mixer: &str) {
        match load_mixer(mixer) {
            Ok(config) => {
                self.mixer = config;
                // A running capture keeps the mixer it started with.
                if self.capture.is_none() {
                    self.app = self.output.engine(self.mixer.clone());
                }
            }
            Err(error) => self.message = error,
        }
        match self.backend.capabilities() {
            Ok(capabilities) => self.capabilities = capabilities,
            Err(error) => self.message = error.to_string(),
        }
        match self.backend.inputs() {
            Ok(inputs) => self.inputs = inputs,
            Err(error) => self.message = error.to_string(),
        }
    }

    fn start(&mut self, options: &AudioInputOptions, output: PreviewOutput) {
        self.close();
        if self.playing.load(Ordering::Acquire) {
            self.message = GAME_HAS_OUTPUT.to_owned();
            return;
        }
        // Before the output: a refused microphone should not take the device.
        let permission = self.backend.permission(&self.app);
        if permission != AudioInputPermission::Granted {
            self.message = refusal(&AudioError::InputPermission(permission));
            return;
        }
        self.output = output;
        self.app = output.engine(self.mixer.clone());
        if let Err(error) = output.open(&mut self.app) {
            self.message = format!("No sound: {error}");
            self.app = output.engine(self.mixer.clone());
            return;
        }
        match self.backend.open(&mut self.app, options) {
            Ok(capture) => self.capture = Some(capture),
            Err(error) => {
                self.message = refusal(&error);
                self.app = output.engine(self.mixer.clone());
            }
        }
    }

    /// Whatever ends a capture keeps what has been recorded from it.
    fn close(&mut self) {
        self.finish_recording();
        self.monitor = None;
        if let Some(mut capture) = self.capture.take() {
            capture.stop();
            self.app = self.output.engine(self.mixer.clone());
        }
    }

    fn start_monitor(&mut self, options: &AudioInputMonitorOptions) {
        let Some(capture) = self.capture.as_mut() else {
            self.message = "Start the capture first.".to_owned();
            return;
        };
        let audio = self.app.world.resource_mut::<AudioState>();
        match capture.monitor(audio, options) {
            Ok(voice) => {
                self.monitor = Some(MonitorStatus {
                    voice,
                    bus: options.bus,
                    volume: options.volume,
                });
            }
            Err(error) => self.message = refusal(&error),
        }
    }

    fn stop_monitor(&mut self) {
        let Some(capture) = self.capture.as_mut() else {
            return;
        };
        let audio = self.app.world.resource_mut::<AudioState>();
        if let Err(error) = capture.stop_monitor(audio, Fade::NONE) {
            self.message = refusal(&error);
        }
        self.monitor = None;
    }

    fn record(&mut self, file: PathBuf, name: String, options: AudioFileRecordingOptions) {
        let Some(capture) = self.capture.as_mut() else {
            self.message = "Start the capture first.".to_owned();
            return;
        };
        if self.take.is_some() {
            self.message = "A recording is already running.".to_owned();
            return;
        }
        match capture.start_file_recording(&file, options) {
            Ok(recording) => {
                self.take = Some(InputTake {
                    recording,
                    file,
                    name,
                });
            }
            Err(error) => {
                self.message = format!("The recording cannot start: {}", refusal(&error));
            }
        }
    }

    /// Close the file, and keep the take if it came out whole.
    fn finish_recording(&mut self) {
        let Some(take) = self.take.take() else {
            return;
        };
        let status = take.recording.finish();
        self.settle(take.file, take.name, status);
    }

    fn settle(&mut self, file: PathBuf, name: String, status: AudioFileRecordingStatus) {
        if let Some(error) = status.error {
            discard(&file);
            self.message = format!("The recording stopped: {error}. Nothing was kept.");
            return;
        }
        if status.limit_reached {
            self.message = format!(
                "The recording reached its limit of {} frames.",
                status.max_frames
            );
        }
        self.serial += 1;
        self.finished = Some(FinishedTake {
            serial: self.serial,
            name,
            file,
            frames: status.frames,
            dropped_frames: status.dropped_frames,
        });
    }

    fn cancel_recording(&mut self) {
        if let Some(take) = self.take.take() {
            take.recording.finish();
            discard(&take.file);
            self.message = "Cancelled. Nothing was kept.".to_owned();
        }
    }

    /// End the running take as a write that failed would: its worker reports the
    /// error, and the rig decides what becomes of the file.
    #[cfg(test)]
    pub(super) fn finish_recording_with_error(&mut self, error: &str) {
        let take = self.take.take().unwrap();
        let mut status = take.recording.finish();
        status.error = Some(error.to_owned());
        self.settle(take.file, take.name, status);
    }

    /// Render by hand and run the frame the render asks for, for a test that
    /// reads what comes out.
    #[cfg(test)]
    pub(super) fn render(&mut self, frames: usize) -> Vec<f32> {
        let output = self
            .app
            .world
            .resource::<AudioState>()
            .render(frames)
            .unwrap();
        self.app.update();
        output
    }

    #[cfg(test)]
    pub(super) fn app(&mut self) -> &mut App {
        &mut self.app
    }
}

impl Rig for InputRig {
    type Command = InputCommand;
    type Status = InputStatus;

    fn handle(&mut self, command: InputCommand) {
        self.message.clear();
        match command {
            InputCommand::Refresh { mixer } => self.refresh(&mixer),
            InputCommand::Ask => {
                if let Err(error) = self.backend.request_permission(&mut self.app) {
                    self.message = refusal(&error);
                }
            }
            InputCommand::Start { options, output } => self.start(&options, output),
            InputCommand::Stop => self.close(),
            InputCommand::Monitor(options) => self.start_monitor(&options),
            InputCommand::StopMonitor => self.stop_monitor(),
            InputCommand::Record {
                file,
                name,
                options,
            } => self.record(file, name, options),
            InputCommand::StopRecording => self.finish_recording(),
            InputCommand::CancelRecording => self.cancel_recording(),
        }
    }

    fn tick(&mut self) {
        self.app.update();
        // The runtime closes the file itself at the limit, or on a write that fails.
        if self
            .take
            .as_ref()
            .is_some_and(|take| take.recording.status().finished)
        {
            self.finish_recording();
        }
        if self.capture.is_some() && self.playing.load(Ordering::Acquire) {
            self.close();
            self.message = GAME_HAS_OUTPUT.to_owned();
            return;
        }
        let Some(capture) = self.capture.as_ref() else {
            return;
        };
        if !capture.is_capturing() {
            let reason = capture
                .error()
                .unwrap_or_else(|| "the input stream stopped".to_owned());
            self.close();
            self.message = format!("The input was lost: {reason}");
            return;
        }
        let voice = self.monitor.map(|monitor| monitor.voice);
        if voice.is_some_and(|voice| {
            self.app.world.resource::<AudioState>().voice_state(voice) == VoiceState::Inactive
        }) {
            self.monitor = None;
        }
    }

    fn status(&self) -> InputStatus {
        let buses = self
            .app
            .world
            .resource::<AudioMixer>()
            .buses()
            .iter()
            .map(|bus| (bus.id, bus.path.clone()))
            .collect();
        InputStatus {
            permission: self.backend.permission(&self.app),
            capabilities: self.capabilities,
            inputs: self.inputs.clone(),
            buses,
            capture: self.capture.as_ref().map(|capture| CaptureStatus {
                suspended: capture.is_suspended(),
                format: capture.format(),
                position: capture.position(),
                diagnostics: capture.diagnostics(),
                processing: capture.processing_status(),
                monitor: self.monitor,
            }),
            recording: self.take.as_ref().map(|take| take.recording.status()),
            finished: self.finished.clone(),
            message: self.message.clone(),
        }
    }

    fn holds(&self) -> bool {
        self.capture.is_some()
    }
}

impl Drop for InputRig {
    fn drop(&mut self) {
        self.cancel_recording();
        self.close();
    }
}

/// What to do about a refusal, where there is something to do.
fn refusal(error: &AudioError) -> String {
    match error {
        AudioError::InputPermission(AudioInputPermission::Denied) => {
            "The microphone is denied. Grant it in the system settings, then start again."
                .to_owned()
        }
        AudioError::InputPermission(AudioInputPermission::Undetermined) => {
            "Ask for the microphone first.".to_owned()
        }
        AudioError::InputPermission(AudioInputPermission::Pending) => {
            "The answer about the microphone has not come yet.".to_owned()
        }
        other => other.to_string(),
    }
}

/// The thread that holds a rig, for as long as the window is open.
pub(super) fn spawn_input(
    backend: impl FnOnce() -> Box<dyn InputBackend> + Send + 'static,
    playing: Arc<AtomicBool>,
) -> Result<Worker<InputRig>, String> {
    Worker::spawn("acacia-audio-input", move || {
        InputRig::new(backend(), playing)
    })
}
