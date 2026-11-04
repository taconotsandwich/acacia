//! The thread behind the Audio Input window. A device takes as long as it likes
//! to open, so nothing here runs on the frame tick.
//!
//! The rig is one engine with the project's mixer and at most one capture. Only
//! `InputCommand::Start` opens the microphone, and whatever ends a capture puts
//! the engine back as it was, which closes the output device too.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::Duration;

use acacia_app::App;
use acacia_audio::{
    AudioConfig, AudioDeviceInfo, AudioError, AudioInputDiagnostics, AudioInputFormat,
    AudioInputMonitorOptions, AudioInputOptions, AudioInputPermission, AudioInputPosition,
    AudioInputProcessingCapabilities, AudioInputProcessingStatus, AudioMixer, AudioState, BusId,
    VoiceId, VoiceState,
};

use super::backend::{InputBackend, InputCapture};
use crate::mixer::load_mixer;
use crate::preview::PreviewOutput;

/// How often a capture is looked after.
const TICK: Duration = Duration::from_millis(20);
/// How often an answer about the microphone is looked for with no capture open.
const IDLE_TICK: Duration = Duration::from_millis(100);
/// How long closing the window waits for a device that will not close.
const STOP_WAIT: Duration = Duration::from_secs(2);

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
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct InputStatus {
    pub permission: AudioInputPermission,
    pub capabilities: AudioInputProcessingCapabilities,
    pub inputs: Vec<AudioDeviceInfo>,
    pub buses: Vec<(BusId, String)>,
    pub capture: Option<CaptureStatus>,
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

pub(super) struct InputRig {
    backend: Box<dyn InputBackend>,
    playing: Arc<AtomicBool>,
    output: PreviewOutput,
    mixer: AudioConfig,
    app: App,
    capture: Option<Box<dyn InputCapture>>,
    monitor: Option<MonitorStatus>,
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
            capabilities: AudioInputProcessingCapabilities::default(),
            inputs: Vec::new(),
            message: String::new(),
        }
    }

    pub(super) fn handle(&mut self, command: InputCommand) {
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

    fn close(&mut self) {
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
        if let Err(error) = capture.stop_monitor(audio) {
            self.message = refusal(&error);
        }
        self.monitor = None;
    }

    /// Run the engine's frame, and let go of what has ended under it.
    pub(super) fn tick(&mut self) {
        self.app.update();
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

    pub(super) fn status(&self) -> InputStatus {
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
            message: self.message.clone(),
        }
    }

    fn holds_capture(&self) -> bool {
        self.capture.is_some()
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

impl Drop for InputRig {
    fn drop(&mut self) {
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

/// The running thread, from the window's side.
pub(super) struct InputWorker {
    commands: Option<Sender<InputCommand>>,
    status: Arc<Mutex<InputStatus>>,
    stopped: Receiver<()>,
}

impl InputWorker {
    pub(super) fn spawn(
        backend: impl FnOnce() -> Box<dyn InputBackend> + Send + 'static,
        playing: Arc<AtomicBool>,
    ) -> Result<Self, String> {
        let (commands, command_rx) = mpsc::channel();
        let (stopped_tx, stopped) = mpsc::channel::<()>();
        let status = Arc::new(Mutex::new(InputStatus::default()));
        let shared = status.clone();
        thread::Builder::new()
            .name("acacia-audio-input".to_owned())
            .spawn(move || {
                let _stopped = stopped_tx;
                run(InputRig::new(backend(), playing), &command_rx, &shared);
            })
            .map_err(|error| format!("Could not start the audio input thread: {error}"))?;
        Ok(Self {
            commands: Some(commands),
            status,
            stopped,
        })
    }

    pub(super) fn send(&self, command: InputCommand) {
        if let Some(commands) = &self.commands {
            let _ = commands.send(command);
        }
    }

    pub(super) fn status(&self) -> InputStatus {
        self.status
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

impl Drop for InputWorker {
    fn drop(&mut self) {
        drop(self.commands.take());
        let _ = self.stopped.recv_timeout(STOP_WAIT);
    }
}

fn run(mut rig: InputRig, commands: &Receiver<InputCommand>, status: &Mutex<InputStatus>) {
    loop {
        let wait = if rig.holds_capture() { TICK } else { IDLE_TICK };
        match commands.recv_timeout(wait) {
            Ok(command) => rig.handle(command),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        rig.tick();
        *status.lock().unwrap_or_else(PoisonError::into_inner) = rig.status();
    }
}
