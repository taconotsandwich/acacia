//! The Audio Input window: the options, permission, format, monitoring and
//! counters of the runtime's microphone input.
//!
//! Opening the window opens nothing. The microphone opens when Start is pressed,
//! and closes with Stop, a lost device, the game starting, or the window closing.

use acacia_audio_mixer::event::automation::MASTER_BUS;
use std::fs;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use acacia_audio::{
    AudioCaptureFormat, AudioDeviceInfo, AudioFileRecordingOptions, AudioFileRecordingStatus,
    AudioInputMonitorOptions, AudioInputOptions, AudioInputPermission, AudioInputProcessingMode,
    AudioInputProcessingOptions, AudioInputProcessingState, BusId,
};
use acacia_editor_rs::{EditorContext, EditorGui, EditorWindow, WindowHandle, editor_window};

use self::backend::LiveInput;
pub use self::rig::{CaptureStatus, InputStatus, MonitorStatus};
use self::rig::{InputCommand, InputRig, spawn_input};
use super::controls::{Bindings, next, number, on_click, on_field, optional};
use super::recording::take::{Inbox, format_name, next_format, scratch_file, take_name};
use super::worker::Worker;
use acacia_audio_session_editor::document::MIXER_SETTINGS_PATH;

use acacia_audio_session_editor::output::{follow_play, preview_output};

pub mod backend;
#[cfg(any(test, feature = "benchmarks"))]
#[doc(hidden)]
pub mod close_workload;
mod rig;

acacia_editor_rs::package_asset!("media/input.html");

const DOCUMENT: &str = "package://acacia-audio/media/input.html";

/// What a field holds until Start or Monitor uses it. An empty field means what
/// the runtime would choose.
#[derive(Debug, Default)]
pub(super) struct InputForm {
    device: Option<String>,
    channels: String,
    source: String,
    rate: String,
    latency: String,
    buffer: String,
    echo: AudioInputProcessingMode,
    noise: AudioInputProcessingMode,
    gain: AudioInputProcessingMode,
    bus: Option<String>,
    volume: String,
    monitor_latency: String,
    record_name: String,
    record_format: AudioCaptureFormat,
    record_frames: String,
}

impl InputForm {
    fn options(&self) -> Result<AudioInputOptions, String> {
        let defaults = AudioInputOptions::default();
        Ok(AudioInputOptions {
            device: self.device.clone(),
            channels: number(&self.channels, defaults.channels)?,
            source_channel: optional(&self.source)?,
            sample_rate: optional(&self.rate)?,
            latency_ms: number(&self.latency, defaults.latency_ms)?,
            buffer_size: number(&self.buffer, defaults.buffer_size)?,
            processing: AudioInputProcessingOptions {
                echo_cancellation: self.echo,
                noise_suppression: self.noise,
                automatic_gain_control: self.gain,
            },
        })
    }

    fn monitor(&self, buses: &[(BusId, String)]) -> Result<AudioInputMonitorOptions, String> {
        let defaults = AudioInputMonitorOptions::default();
        let bus = match &self.bus {
            None => defaults.bus,
            Some(path) => buses
                .iter()
                .find(|(_, candidate)| candidate == path)
                .map(|(bus, _)| *bus)
                .ok_or_else(|| format!("The mixer has no bus '{path}' any more."))?,
        };
        Ok(AudioInputMonitorOptions {
            bus,
            volume: number(&self.volume, defaults.volume)?,
            latency_ms: number(&self.monitor_latency, defaults.latency_ms)?,
            ..defaults
        })
    }

    fn recording(&self) -> Result<AudioFileRecordingOptions, String> {
        let defaults = AudioFileRecordingOptions::default();
        Ok(AudioFileRecordingOptions {
            format: self.record_format,
            max_frames: number(&self.record_frames, defaults.max_frames)?,
            ..defaults
        })
    }

    fn next_device(&mut self, inputs: &[AudioDeviceInfo]) {
        self.device = next(inputs.iter().map(|input| &input.id), self.device.as_ref());
    }

    fn next_bus(&mut self, buses: &[(BusId, String)]) {
        self.bus = next(buses.iter().map(|(_, path)| path), self.bus.as_ref());
    }
}

fn next_mode(mode: AudioInputProcessingMode) -> AudioInputProcessingMode {
    match mode {
        AudioInputProcessingMode::Disabled => AudioInputProcessingMode::Preferred,
        AudioInputProcessingMode::Preferred => AudioInputProcessingMode::Required,
        AudioInputProcessingMode::Required => AudioInputProcessingMode::RequireDisabled,
        AudioInputProcessingMode::RequireDisabled => AudioInputProcessingMode::Disabled,
    }
}

fn mode_name(mode: AudioInputProcessingMode) -> &'static str {
    match mode {
        AudioInputProcessingMode::Disabled => "off if it can be",
        AudioInputProcessingMode::Preferred => "on if it can be",
        AudioInputProcessingMode::Required => "must be on",
        AudioInputProcessingMode::RequireDisabled => "must be off",
    }
}

fn permission_name(permission: AudioInputPermission) -> &'static str {
    match permission {
        AudioInputPermission::Undetermined => "not asked yet",
        AudioInputPermission::Pending => "waiting for the answer",
        AudioInputPermission::Granted => "allowed",
        AudioInputPermission::Denied => "denied",
    }
}

fn supported(yes: bool) -> &'static str {
    if yes { "supported" } else { "not supported" }
}

fn state_name(state: AudioInputProcessingState) -> &'static str {
    match state {
        AudioInputProcessingState::Unknown => "unknown",
        AudioInputProcessingState::Disabled => "off",
        AudioInputProcessingState::Enabled => "on",
    }
}

/// Everything the document shows.
pub(super) fn lines(
    status: &InputStatus,
    form: &InputForm,
    note: &str,
) -> Vec<(&'static str, String)> {
    let capabilities = status.capabilities;
    let mut processing = format!(
        "Here: echo cancellation {}, noise suppression {}, automatic gain {}.",
        supported(capabilities.echo_cancellation),
        supported(capabilities.noise_suppression),
        supported(capabilities.automatic_gain_control),
    );
    let capture = status.capture.as_ref();
    if let Some(now) = capture.and_then(|capture| capture.processing) {
        processing.push_str(&format!(
            " Now: echo cancellation {}, noise suppression {}, automatic gain {}.",
            state_name(now.echo_cancellation),
            state_name(now.noise_suppression),
            state_name(now.automatic_gain_control),
        ));
    }
    let device = form.device.as_ref().map_or("The default input", |id| {
        status
            .inputs
            .iter()
            .find(|input| input.id == *id)
            .map_or(id.as_str(), |input| input.name.as_str())
    });
    let monitor =
        capture
            .and_then(|capture| capture.monitor)
            .map_or("Monitor off.".to_owned(), |monitor| {
                let bus = status
                    .buses
                    .iter()
                    .find(|(bus, _)| *bus == monitor.bus)
                    .map_or("a bus that is gone", |(_, path)| path.as_str());
                format!("Monitoring on {bus} at {:.2}.", monitor.volume)
            });
    vec![
        (
            "input-permission",
            format!("Microphone: {}.", permission_name(status.permission)),
        ),
        ("input-device", format!("Device: {device}.")),
        ("input-processing", processing),
        ("input-state", state_line(capture)),
        ("input-format", format_line(capture)),
        ("input-counters", counters_line(capture)),
        ("input-monitor", monitor),
        (
            "input-record-format",
            format_name(form.record_format).to_owned(),
        ),
        ("input-record-state", record_line(status.recording.as_ref())),
        (
            "input-bus",
            form.bus.as_deref().unwrap_or(MASTER_BUS).to_owned(),
        ),
        ("input-echo", mode_name(form.echo).to_owned()),
        ("input-noise", mode_name(form.noise).to_owned()),
        ("input-gain", mode_name(form.gain).to_owned()),
        (
            "input-message",
            if note.is_empty() {
                status.message.clone()
            } else {
                note.to_owned()
            },
        ),
    ]
}

/// A file recording of the input has no pause in the runtime.
fn record_line(recording: Option<&AudioFileRecordingStatus>) -> String {
    let Some(recording) = recording else {
        return "Not recording.".to_owned();
    };
    format!(
        "Recording: {} of at most {} frames. Dropped: {} frames, {} from the queue, {} breaks.",
        recording.frames,
        recording.max_frames,
        recording.dropped_frames,
        recording.queue_dropped_frames,
        recording.discontinuities,
    )
}

fn state_line(capture: Option<&CaptureStatus>) -> String {
    match capture {
        None => "Not capturing.".to_owned(),
        Some(capture) => {
            let doing = if capture.suspended {
                "Suspended by the system"
            } else {
                "Capturing"
            };
            format!(
                "{doing}: {} frames captured, {} consumed.",
                capture.position.captured, capture.position.consumed
            )
        }
    }
}

fn format_line(capture: Option<&CaptureStatus>) -> String {
    let Some(format) = capture.and_then(|capture| capture.format.as_ref()) else {
        return String::new();
    };
    format!(
        "{}: {} Hz, {} channels from the device; {} Hz, {} channels delivered.",
        format.device_name,
        format.device_sample_rate,
        format.device_channels,
        format.sample_rate,
        format.channels,
    )
}

fn counters_line(capture: Option<&CaptureStatus>) -> String {
    let Some(diagnostics) = capture.map(|capture| capture.diagnostics) else {
        return String::new();
    };
    format!(
        "Overflows: {} ({} frames). Monitor: {} frames over, {} frames under.",
        diagnostics.overflows,
        diagnostics.overflow_frames,
        diagnostics.monitor_overflow_frames,
        diagnostics.monitor_underrun_frames,
    )
}

pub(super) fn project_mixer() -> Result<String, String> {
    let context = EditorContext::current()?;
    let Some(root) = context.project_root() else {
        return Ok(String::new());
    };
    Ok(fs::read_to_string(root.join(MIXER_SETTINGS_PATH)).unwrap_or_default())
}

#[derive(Default)]
pub struct AudioInputWindow {
    gui: Option<EditorGui<Self>>,
    worker: Option<Worker<InputRig>>,
    playing: Arc<AtomicBool>,
    play_subscription: Option<u64>,
    form: InputForm,
    /// Why what was typed will not do.
    note: String,
    inbox: Inbox,
    bindings: Bindings,
}

#[editor_window(
    id = "acacia-audio.audio-input",
    title = "Audio Input",
    category = "Audio"
)]
impl EditorWindow for AudioInputWindow {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), String> {
        self.gui = Some(gui.clone());
        gui.load(DOCUMENT)?;
        on_click(gui, "input-ask", |window| window.send(InputCommand::Ask))?;
        on_click(gui, "input-refresh", Self::refresh)?;
        on_click(gui, "input-start", Self::start)?;
        on_click(gui, "input-stop", |window| window.send(InputCommand::Stop))?;
        on_click(gui, "input-monitor-start", Self::start_monitor)?;
        on_click(gui, "input-monitor-stop", |window| {
            window.send(InputCommand::StopMonitor);
        })?;
        on_click(gui, "input-record", Self::record)?;
        on_click(gui, "input-record-stop", |window| {
            window.send(InputCommand::StopRecording);
        })?;
        on_click(gui, "input-record-cancel", |window| {
            window.send(InputCommand::CancelRecording);
        })?;
        on_click(gui, "input-record-format-next", |window| {
            window.form.record_format = next_format(window.form.record_format);
        })?;
        on_click(gui, "input-device-next", |window| {
            let inputs = window.status().inputs;
            window.form.next_device(&inputs);
        })?;
        on_click(gui, "input-bus-next", |window| {
            let buses = window.status().buses;
            window.form.next_bus(&buses);
        })?;
        on_click(gui, "input-echo-next", |window| {
            window.form.echo = next_mode(window.form.echo);
        })?;
        on_click(gui, "input-noise-next", |window| {
            window.form.noise = next_mode(window.form.noise);
        })?;
        on_click(gui, "input-gain-next", |window| {
            window.form.gain = next_mode(window.form.gain);
        })?;
        on_field(gui, "input-channels", |window| &mut window.form.channels)?;
        on_field(gui, "input-source", |window| &mut window.form.source)?;
        on_field(gui, "input-rate", |window| &mut window.form.rate)?;
        on_field(gui, "input-latency", |window| &mut window.form.latency)?;
        on_field(gui, "input-buffer", |window| &mut window.form.buffer)?;
        on_field(gui, "input-volume", |window| &mut window.form.volume)?;
        on_field(gui, "input-monitor-latency", |window| {
            &mut window.form.monitor_latency
        })?;
        on_field(gui, "input-record-name", |window| {
            &mut window.form.record_name
        })?;
        on_field(gui, "input-record-frames", |window| {
            &mut window.form.record_frames
        })?;
        self.play_subscription = Some(follow_play(&self.playing)?);
        self.worker = Some(spawn_input(|| Box::new(LiveInput), self.playing.clone())?);
        self.refresh();
        Ok(())
    }

    fn on_update(&mut self, _window: &WindowHandle) -> Result<(), String> {
        let status = self.status();
        self.inbox.receive(status.finished.as_ref());
        let mut now = lines(&status, &self.form, &self.note);
        now.push(("input-record-result", self.inbox.result.clone()));
        if let Some(gui) = &self.gui {
            self.bindings.show(gui, now);
        }
        Ok(())
    }

    fn on_closed(&mut self, _window: &WindowHandle) -> Result<(), String> {
        self.inbox.receive(self.status().finished.as_ref());
        self.worker = None;
        if let Some(subscription) = self.play_subscription.take() {
            EditorContext::current()?.events.unsubscribe(subscription);
        }
        Ok(())
    }
}

impl AudioInputWindow {
    fn status(&self) -> InputStatus {
        self.worker.as_ref().map(Worker::status).unwrap_or_default()
    }

    fn send(&mut self, command: InputCommand) {
        self.note.clear();
        if let Some(worker) = &self.worker {
            worker.send(command);
        }
    }

    fn refresh(&mut self) {
        match project_mixer() {
            Ok(mixer) => self.send(InputCommand::Refresh { mixer }),
            Err(error) => self.note = error,
        }
    }

    fn start(&mut self) {
        match self.form.options() {
            Ok(options) => self.send(InputCommand::Start {
                options,
                output: preview_output(),
            }),
            Err(error) => self.note = error,
        }
    }

    fn record(&mut self) {
        let command = self.form.recording().and_then(|options| {
            Ok(InputCommand::Record {
                file: scratch_file(),
                name: take_name(&self.form.record_name)?,
                options,
            })
        });
        match command {
            Ok(command) => self.send(command),
            Err(error) => self.note = error,
        }
    }

    fn start_monitor(&mut self) {
        match self.form.monitor(&self.status().buses) {
            Ok(options) => self.send(InputCommand::Monitor(options)),
            Err(error) => self.note = error,
        }
    }
}

#[cfg(test)]
#[path = "../tests/media/input.rs"]
mod tests;
