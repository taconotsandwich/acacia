//! What the Audio Recording window's thread holds: at most one take, on an engine
//! of its own with the project's mixer, written by the runtime's bus capture.
//!
//! A recording goes at the pace of the output. An export renders by hand, as fast
//! as the disk takes it, and the runtime's writer makes such a render wait rather
//! than drop a frame. Whatever ends a take closes its file: a kept one goes to the
//! window, and any other is removed.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use acacia_app::App;
use acacia_audio::{
    AudioBankLoadOptions, AudioCaptureFormat, AudioCaptureOptions, AudioCaptureStatus, AudioClip,
    AudioClipLoadType, AudioConfig, AudioMixer, AudioPcmFormat, AudioState, BusId, PlayOptions,
};
use acacia_audio_codec::stream::source::StreamSource;

use super::take::{FinishedTake, discard};
use crate::media::worker::{Rig, Worker};
use acacia_audio_session_editor::catalog::load_mixer;
use acacia_audio_session_editor::output::{PreviewOutput, codec_of};

const GAME_HAS_OUTPUT: &str = "Recording waits while the game plays.";
const GAME_STARTED: &str = "The game started, so the recording stopped.";
const CANCELLED: &str = "Cancelled. Nothing was kept.";
const BANK: &str = "recording";
const CLIP: &str = "source";
const MOST_CLIP_FRAMES: u64 = u32::MAX as u64;
/// How much an export renders between looks at the commands.
const EXPORT_SLICE: u64 = 1 << 16;

/// The selected configuration of a take.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct TakePlan {
    /// The text of the project's mixer settings, or nothing for the default.
    pub mixer: String,
    pub clip: PathBuf,
    /// The bus the clip plays on, and the one written.
    pub bus: String,
    pub format: AudioCaptureFormat,
    /// Where the writer writes, which must not exist yet.
    pub file: PathBuf,
    /// What to call the take in the project.
    pub name: String,
}

#[derive(Debug, Clone, PartialEq)]
pub(super) enum RecordingCommand {
    /// Read the mixer's buses again.
    Refresh {
        mixer: String,
    },
    Record {
        plan: Box<TakePlan>,
        output: PreviewOutput,
    },
    /// These seconds with no device, or the whole clip.
    Export {
        plan: Box<TakePlan>,
        seconds: Option<f64>,
    },
    Pause(bool),
    /// Keep a recording. An export has nothing to keep until it is whole.
    Stop,
    Cancel,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct RecordingStatus {
    pub buses: Vec<String>,
    pub take: Option<RunningTake>,
    pub finished: Option<FinishedTake>,
    /// What the runtime last said about the device under the take.
    pub output_error: Option<String>,
    pub message: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RunningTake {
    pub bus: String,
    pub format: Option<AudioPcmFormat>,
    pub capture: AudioCaptureStatus,
    /// The frames an export is to come to. A recording goes on until stopped.
    pub export_frames: Option<u64>,
}

/// What moves the engine along.
#[derive(Debug, Clone, Copy)]
enum Pace {
    /// The device.
    Device,
    /// No device: render as the time passes, as one would.
    Clock(Instant),
    /// An export: render these frames as fast as they go.
    Export { total: u64, rendered: u64 },
}

fn described(error: impl ToString) -> String {
    error.to_string()
}

fn config_of(mixer: &str) -> Result<AudioConfig, String> {
    if mixer.trim().is_empty() {
        Ok(AudioConfig::default())
    } else {
        load_mixer(mixer)
    }
}

fn load_clip(state: &AudioState, file: &Path) -> Result<AudioClip, String> {
    let refused = |error: String| format!("Clip {}: {error}", file.display());
    let codec = codec_of(file).map_err(refused)?;
    let banks = state.banks();
    let bank = banks
        .create(BANK)
        .map_err(|error| refused(error.to_string()))?;
    banks
        .load_clip(
            bank,
            CLIP,
            StreamSource::Path(Arc::from(file)),
            AudioBankLoadOptions {
                codec,
                load_type: AudioClipLoadType::Buffer,
                max_frames: MOST_CLIP_FRAMES,
            },
        )
        .map_err(|error| refused(error.to_string()))?;
    let clip = banks
        .asset::<AudioClip>(bank, CLIP)
        .map_err(|error| refused(error.to_string()))?
        .get()
        .ok_or_else(|| refused("it loaded but holds no sound".to_owned()))?;
    Ok((*clip).clone())
}

/// A clip playing on an engine with its bus going to a file.
struct Take {
    app: App,
    bus: BusId,
    plan: TakePlan,
    pace: Pace,
}

impl Take {
    /// The engine and the clip, with nothing written or playing yet.
    fn prepare(
        plan: TakePlan,
        output: PreviewOutput,
        pace: Pace,
    ) -> Result<(Self, AudioClip), String> {
        let mut app = output.engine(config_of(&plan.mixer)?);
        output
            .open(&mut app)
            .map_err(|error| format!("No sound: {error}"))?;
        let bus = app
            .world
            .resource::<AudioMixer>()
            .find_bus(&plan.bus)
            .ok_or_else(|| format!("The mixer has no bus '{}'.", plan.bus))?;
        let clip = load_clip(&app.world.resource::<AudioState>(), &plan.clip)?;
        let take = Self {
            app,
            bus,
            plan,
            pace,
        };
        Ok((take, clip))
    }

    /// Open the file, and play the clip into it.
    fn roll(&mut self, clip: &AudioClip) -> Result<(), String> {
        let file = &self.plan.file;
        self.app
            .world
            .resource_mut::<AudioMixer>()
            .start_capture(
                self.bus,
                file,
                &AudioCaptureOptions {
                    format: self.plan.format,
                    ..AudioCaptureOptions::default()
                },
            )
            .map_err(|error| {
                format!("The take cannot be written to {}: {error}", file.display())
            })?;
        let played = self.app.world.resource_mut::<AudioState>().play(
            clip,
            &PlayOptions {
                bus: self.bus,
                ..PlayOptions::default()
            },
        );
        if let Err(error) = played {
            let _ = self.close();
            discard(&self.plan.file);
            return Err(error.to_string());
        }
        Ok(())
    }

    fn sample_rate(&self) -> u32 {
        self.app
            .world
            .resource::<AudioState>()
            .clock_handle()
            .sample_rate()
    }

    /// Run the engine's frame, rendering on the way when no device does.
    fn step(&mut self) -> Result<(), String> {
        let rate = self.sample_rate();
        let frames = match &mut self.pace {
            Pace::Device => 0,
            Pace::Clock(since) => {
                let frames = (since.elapsed().as_secs_f64() * f64::from(rate)) as u64;
                *since = Instant::now();
                frames
            }
            Pace::Export { total, rendered } => {
                let frames = (*total - *rendered).min(EXPORT_SLICE);
                *rendered += frames;
                frames
            }
        };
        self.render(frames as usize).map(drop)
    }

    fn render(&mut self, frames: usize) -> Result<Vec<f32>, String> {
        let output = if frames == 0 {
            Vec::new()
        } else {
            self.app
                .world
                .resource::<AudioState>()
                .render(frames)
                .map_err(described)?
        };
        self.app.update();
        Ok(output)
    }

    fn capture(&self) -> AudioCaptureStatus {
        self.app
            .world
            .resource::<AudioMixer>()
            .capture_status(self.bus)
            .unwrap_or_default()
    }

    /// Close the file, and say where the capture ended.
    fn close(&mut self) -> Result<AudioCaptureStatus, String> {
        self.app
            .world
            .resource_mut::<AudioMixer>()
            .stop_capture(self.bus)
            .map_err(described)?
            .ok_or_else(|| "the capture went away".to_owned())
    }

    fn export_frames(&self) -> Option<u64> {
        match self.pace {
            Pace::Export { total, .. } => Some(total),
            _ => None,
        }
    }

    /// Why a closed capture will not do as a take, if it will not.
    fn fault(&self, status: &AudioCaptureStatus) -> Option<String> {
        status.error.clone().or_else(|| {
            let total = self
                .export_frames()
                .filter(|total| *total != status.frames)?;
            Some(format!(
                "the export came to {} of {total} frames",
                status.frames
            ))
        })
    }

    fn status(&self) -> RunningTake {
        RunningTake {
            bus: self.plan.bus.clone(),
            format: self.app.world.resource::<AudioState>().mix_format(),
            capture: self.capture(),
            export_frames: self.export_frames(),
        }
    }
}

fn stopped(why: &str) -> String {
    format!("The take stopped: {why}. Nothing was kept.")
}

pub(super) struct RecordingRig {
    playing: Arc<AtomicBool>,
    buses: Vec<String>,
    take: Option<Take>,
    finished: Option<FinishedTake>,
    serial: u64,
    output_error: Option<String>,
    message: String,
}

impl RecordingRig {
    pub(super) fn new(playing: Arc<AtomicBool>) -> Self {
        Self {
            playing,
            buses: Vec::new(),
            take: None,
            finished: None,
            serial: 0,
            output_error: None,
            message: String::new(),
        }
    }

    fn refresh(&mut self, mixer: &str) {
        match config_of(mixer) {
            Ok(config) => {
                let app = PreviewOutput::Manual.engine(config);
                let mixer = app.world.resource::<AudioMixer>();
                self.buses = mixer.buses().iter().map(|bus| bus.path.clone()).collect();
            }
            Err(error) => self.message = error,
        }
    }

    fn start(&mut self, opened: Result<Take, String>) {
        self.output_error = None;
        match opened {
            Ok(take) => self.take = Some(take),
            Err(error) => self.message = error,
        }
    }

    fn record(&mut self, plan: TakePlan, output: PreviewOutput) {
        if self.take.is_some() {
            self.message = "A take is already running.".to_owned();
            return;
        }
        if self.playing.load(Ordering::Acquire) {
            self.message = GAME_HAS_OUTPUT.to_owned();
            return;
        }
        let pace = if output == PreviewOutput::Manual {
            Pace::Clock(Instant::now())
        } else {
            Pace::Device
        };
        let opened = Take::prepare(plan, output, pace).and_then(|(mut take, clip)| {
            take.roll(&clip)?;
            Ok(take)
        });
        self.start(opened);
    }

    /// No device takes part, so the game playing does not stop an export.
    fn export(&mut self, plan: TakePlan, seconds: Option<f64>) {
        if self.take.is_some() {
            self.message = "A take is already running.".to_owned();
            return;
        }
        let pace = Pace::Export {
            total: 0,
            rendered: 0,
        };
        let opened =
            Take::prepare(plan, PreviewOutput::Manual, pace).and_then(|(mut take, clip)| {
                let seconds = seconds.unwrap_or(clip.duration);
                let total = (seconds * f64::from(take.sample_rate())).round() as u64;
                if total == 0 {
                    return Err("There is nothing to export: the length is zero.".to_owned());
                }
                take.pace = Pace::Export { total, rendered: 0 };
                take.roll(&clip)?;
                Ok(take)
            });
        self.start(opened);
    }

    fn pause(&mut self, paused: bool) {
        let Some(take) = &mut self.take else {
            self.message = "Nothing is recording.".to_owned();
            return;
        };
        if take.export_frames().is_some() {
            self.message = "An export does not pause.".to_owned();
            return;
        }
        let mixer = take.app.world.resource_mut::<AudioMixer>();
        if let Err(error) = mixer.set_capture_paused(take.bus, paused) {
            self.message = error.to_string();
        }
    }

    fn stop(&mut self) {
        if self
            .take
            .as_ref()
            .is_some_and(|take| take.export_frames().is_some())
        {
            self.abandon(CANCELLED.to_owned());
        } else {
            self.finish();
        }
    }

    /// Close the file, and keep the take if it came out whole.
    fn finish(&mut self) {
        let Some(mut take) = self.take.take() else {
            return;
        };
        let closed = take.close();
        let fault = closed
            .as_ref()
            .map_or_else(|error| Some(error.clone()), |status| take.fault(status));
        match (closed, fault) {
            (Ok(status), None) => {
                self.serial += 1;
                self.finished = Some(FinishedTake {
                    serial: self.serial,
                    name: take.plan.name,
                    file: take.plan.file,
                    frames: status.frames,
                    dropped_frames: status.dropped_frames,
                });
            }
            (_, fault) => {
                discard(&take.plan.file);
                self.message = stopped(&fault.unwrap_or_default());
            }
        }
    }

    /// Give up the take in progress and its file.
    fn abandon(&mut self, message: String) {
        if let Some(mut take) = self.take.take() {
            let _ = take.close();
            discard(&take.plan.file);
            self.message = message;
        }
    }

    /// Render by hand, for a test that reads what comes out.
    #[cfg(test)]
    pub(super) fn render_now(&mut self, frames: usize) -> Vec<f32> {
        self.take
            .as_mut()
            .expect("a take to render")
            .render(frames)
            .unwrap()
    }
}

impl Rig for RecordingRig {
    type Command = RecordingCommand;
    type Status = RecordingStatus;

    fn handle(&mut self, command: RecordingCommand) {
        self.message.clear();
        match command {
            RecordingCommand::Refresh { mixer } => self.refresh(&mixer),
            RecordingCommand::Record { plan, output } => self.record(*plan, output),
            RecordingCommand::Export { plan, seconds } => self.export(*plan, seconds),
            RecordingCommand::Pause(paused) => self.pause(paused),
            RecordingCommand::Stop => self.stop(),
            RecordingCommand::Cancel => self.abandon(CANCELLED.to_owned()),
        }
    }

    fn tick(&mut self) {
        let Some(take) = &mut self.take else {
            return;
        };
        let live = take.export_frames().is_none();
        if live && self.playing.load(Ordering::Acquire) {
            self.finish();
            self.message = GAME_STARTED.to_owned();
            return;
        }
        if let Err(error) = take.step() {
            self.abandon(stopped(&error));
            return;
        }
        self.output_error = take
            .app
            .world
            .resource::<AudioState>()
            .output_error()
            .map(str::to_owned);
        if let Some(error) = take.capture().error {
            self.abandon(stopped(&error));
            return;
        }
        if matches!(take.pace, Pace::Export { total, rendered } if rendered == total) {
            self.finish();
        }
    }

    fn status(&self) -> RecordingStatus {
        RecordingStatus {
            buses: self.buses.clone(),
            take: self.take.as_ref().map(Take::status),
            finished: self.finished.clone(),
            output_error: self.output_error.clone(),
            message: self.message.clone(),
        }
    }

    fn holds(&self) -> bool {
        self.take.is_some()
    }
}

impl Drop for RecordingRig {
    fn drop(&mut self) {
        self.abandon(String::new());
    }
}

/// The thread that holds a rig, for as long as the window is open.
pub(super) fn spawn_recording(playing: Arc<AtomicBool>) -> Result<Worker<RecordingRig>, String> {
    Worker::spawn("acacia-audio-recording", move || RecordingRig::new(playing))
}
