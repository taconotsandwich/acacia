//! The Audio Recording window: a clip played through the project's mixer and one
//! bus written to a file, at the pace of the output or offline as fast as it
//! renders. A finished take comes into the project through the asset pipeline.
//!
//! Closing the window throws away a take still running.

use acacia_audio_mixer::event::automation::MASTER_BUS;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use acacia_audio::AudioCaptureFormat;
use acacia_editor_rs::{EditorContext, EditorGui, EditorWindow, WindowHandle, editor_window};

use self::rig::{RecordingCommand, RecordingRig, TakePlan, spawn_recording};
pub use self::rig::{RecordingStatus, RunningTake};
pub use self::take::FinishedTake;
use self::take::{Inbox, format_name, next_format, scratch_file, take_name};
use super::controls::{Bindings, next, on_click, on_field, optional};
use super::input::project_mixer;
use super::worker::Worker;
use acacia_audio_session_editor::document::host;

use acacia_audio_session_editor::output::{codec_of, follow_play, preview_output};

mod rig;
pub(super) mod take;

acacia_editor_rs::package_asset!("media/recording.html");

const DOCUMENT: &str = "package://acacia-audio/media/recording.html";
const LONGEST_EXPORT: f64 = 3_600.0;

/// What the controls hold until Record or Export uses it.
#[derive(Debug, Default)]
pub(super) struct RecordingForm {
    clip: Option<String>,
    bus: Option<String>,
    format: AudioCaptureFormat,
    seconds: String,
    name: String,
}

impl RecordingForm {
    /// The length to export, or none for the whole clip.
    fn seconds(&self) -> Result<Option<f64>, String> {
        match optional::<f64>(&self.seconds)? {
            Some(seconds) if !(seconds > 0.0 && seconds <= LONGEST_EXPORT) => Err(format!(
                "'{}' is not a length from 0 to {LONGEST_EXPORT} seconds.",
                self.seconds.trim()
            )),
            seconds => Ok(seconds),
        }
    }

    fn plan(&self) -> Result<TakePlan, String> {
        let clip = self.clip.as_ref().ok_or("Choose a clip first.")?;
        let context = EditorContext::current().map_err(|error| error.to_string())?;
        let root = context.project_root().ok_or("No project is open")?;
        Ok(TakePlan {
            mixer: project_mixer()?,
            clip: root.join(clip),
            bus: self.bus.as_deref().unwrap_or(MASTER_BUS).to_owned(),
            format: self.format,
            file: scratch_file(),
            name: take_name(&self.name)?,
        })
    }
}

/// The sound files of the project.
fn clips() -> Result<Vec<String>, String> {
    let mut clips: Vec<String> = host::assets_under("assets")
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|asset| asset.path)
        .filter(|path| codec_of(Path::new(path)).is_ok())
        .collect();
    clips.sort();
    Ok(clips)
}

fn state_line(take: Option<&RunningTake>) -> String {
    let Some(take) = take else {
        return "Not recording.".to_owned();
    };
    let frames = take.capture.frames;
    match take.export_frames {
        Some(total) => format!("Exporting {}: {frames} of {total} frames.", take.bus),
        None if take.capture.paused => format!("Paused on {}: {frames} frames.", take.bus),
        None => format!("Recording {}: {frames} frames.", take.bus),
    }
}

fn counters_line(take: Option<&RunningTake>) -> String {
    let Some(take) = take else {
        return String::new();
    };
    let dropped = take.capture.dropped_frames;
    match take.format {
        Some(format) => format!(
            "{} Hz, {} channels. Dropped: {dropped} frames.",
            format.sample_rate, format.channels
        ),
        None => format!("Dropped: {dropped} frames."),
    }
}

/// Everything the document shows.
pub(super) fn lines(
    status: &RecordingStatus,
    form: &RecordingForm,
    result: &str,
    note: &str,
) -> Vec<(&'static str, String)> {
    let take = status.take.as_ref();
    vec![
        (
            "record-clip",
            form.clip.as_deref().unwrap_or("Choose a clip.").to_owned(),
        ),
        ("record-bus", form.bus.as_deref().unwrap_or(MASTER_BUS).to_owned()),
        ("record-format", format_name(form.format).to_owned()),
        ("record-state", state_line(take)),
        ("record-counters", counters_line(take)),
        (
            "record-output",
            status
                .output_error
                .as_ref()
                .map_or(String::new(), |error| format!("Output error: {error}")),
        ),
        ("record-result", result.to_owned()),
        (
            "record-message",
            if note.is_empty() {
                status.message.clone()
            } else {
                note.to_owned()
            },
        ),
    ]
}

#[derive(Default)]
pub struct RecordingWindow {
    gui: Option<EditorGui<Self>>,
    worker: Option<Worker<RecordingRig>>,
    playing: Arc<AtomicBool>,
    play_subscription: Option<u64>,
    form: RecordingForm,
    inbox: Inbox,
    /// Why what was typed will not do.
    note: String,
    bindings: Bindings,
}

#[editor_window(id = "acacia-audio.recording", title = "Audio Recording", category = "Audio")]
impl EditorWindow for RecordingWindow {
    fn create_gui(&mut self, gui: &EditorGui<Self>) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.gui = Some(gui.clone());
        gui.load(DOCUMENT)?;
        on_click(gui, "record-refresh", Self::refresh)?;
        on_click(gui, "record-clip-next", Self::next_clip)?;
        on_click(gui, "record-bus-next", |window| {
            let buses = window.status().buses;
            window.form.bus = next(buses.iter(), window.form.bus.as_ref());
        })?;
        on_click(gui, "record-format-next", |window| {
            window.form.format = next_format(window.form.format);
        })?;
        on_click(gui, "record-start", Self::record)?;
        on_click(gui, "record-pause", |window| {
            window.send(RecordingCommand::Pause(true));
        })?;
        on_click(gui, "record-resume", |window| {
            window.send(RecordingCommand::Pause(false));
        })?;
        on_click(gui, "record-stop", |window| {
            window.send(RecordingCommand::Stop);
        })?;
        on_click(gui, "record-cancel", |window| {
            window.send(RecordingCommand::Cancel);
        })?;
        on_click(gui, "record-export", Self::export)?;
        on_field(gui, "record-seconds", |window| &mut window.form.seconds)?;
        on_field(gui, "record-name", |window| &mut window.form.name)?;
        self.play_subscription = Some(follow_play(&self.playing)?);
        self.worker = Some(spawn_recording(self.playing.clone())?);
        self.refresh();
        Ok(())
    }

    fn on_update(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        let status = self.status();
        self.inbox.receive(status.finished.as_ref());
        let now = lines(&status, &self.form, &self.inbox.result, &self.note);
        if let Some(gui) = &self.gui {
            self.bindings.show(gui, now)?;
        }
        Ok(())
    }

    fn on_closed(&mut self, _window: &WindowHandle) -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
        self.inbox.receive(self.status().finished.as_ref());
        self.worker = None;
        if let Some(subscription) = self.play_subscription.take() {
            EditorContext::current()?.events.unsubscribe(subscription);
        }
        Ok(())
    }
}

impl RecordingWindow {
    fn status(&self) -> RecordingStatus {
        self.worker.as_ref().map(Worker::status).unwrap_or_default()
    }

    fn send(&mut self, command: RecordingCommand) {
        self.note.clear();
        if let Some(worker) = &self.worker {
            worker.send(command);
        }
    }

    fn refresh(&mut self) {
        match project_mixer() {
            Ok(mixer) => self.send(RecordingCommand::Refresh { mixer }),
            Err(error) => self.note = error,
        }
    }

    fn next_clip(&mut self) {
        match clips() {
            Ok(clips) => self.form.clip = next(clips.iter(), self.form.clip.as_ref()),
            Err(error) => self.note = error,
        }
    }

    fn record(&mut self) {
        match self.form.plan() {
            Ok(plan) => self.send(RecordingCommand::Record {
                plan: Box::new(plan),
                output: preview_output(),
            }),
            Err(error) => self.note = error,
        }
    }

    fn export(&mut self) {
        let command = self.form.seconds().and_then(|seconds| {
            Ok(RecordingCommand::Export {
                plan: Box::new(self.form.plan()?),
                seconds,
            })
        });
        match command {
            Ok(command) => self.send(command),
            Err(error) => self.note = error,
        }
    }
}

#[cfg(test)]
#[path = "../tests/media/recording.rs"]
mod tests;
