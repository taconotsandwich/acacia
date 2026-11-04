//! The thread that owns the preview engine. Opening a device or a file takes
//! as long as the device or the disk likes, so nothing here runs on the frame
//! tick: the provider passes messages, and this thread does the waiting.
//!
//! An engine lives exactly as long as one audition. Dropping it stops the
//! voice, frees the clip and closes the device, so an idle preview holds none
//! of them.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_audio::stream::source::StreamSource;
use acacia_audio::{
    AudioBackend, AudioBankLoadOptions, AudioClip, AudioClipLoadType, AudioCodec, AudioConfig,
    AudioEventDefinition, AudioInspection, AudioMixer, AudioOutputMode, AudioPlugin, AudioState,
    Instrument, PlayOptions, VoiceId, VoiceState, switch_audio_output_mode,
};
use acacia_loader::AssetLoaderPlugin;

use crate::document::parse_document;

/// How often a playing engine is looked after.
const TICK: Duration = Duration::from_millis(20);
/// How long stopping waits for a device that will not close before the thread
/// is left to finish alone.
const STOP_WAIT: Duration = Duration::from_secs(2);
/// The most frames to scan for the length of a stream that does not say.
const SCAN_FRAMES: u64 = u32::MAX as u64;

const BANK: &str = "preview";
const CLIP: &str = "clip";

/// What previews render to.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PreviewOutput {
    /// The system's output device, held only while a voice plays.
    #[default]
    Device,
    /// No device: the engine renders at the pace of one and drops the result.
    Manual,
    /// A device this platform cannot open, standing in for a host with none.
    Unavailable,
}

impl PreviewOutput {
    fn config(self) -> AudioConfig {
        AudioConfig {
            output_backend: (self == Self::Unavailable).then_some(if cfg!(target_os = "windows") {
                AudioBackend::CoreAudio
            } else {
                AudioBackend::Wasapi
            }),
            ..AudioConfig::default()
        }
    }
}

/// What a preview holds right now. All of it but `auditions` returns to zero
/// when the preview ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PreviewCounters {
    /// Threads running an engine or waiting to. One after the first preview,
    /// until the session stops.
    pub workers: usize,
    pub engines: usize,
    pub voices: usize,
    pub devices: usize,
    pub loaded_clips: usize,
    pub resident_bytes: u64,
    /// Every audition that started, which only grows.
    pub auditions: u64,
}

impl PreviewCounters {
    /// Nothing is playing, loaded or open.
    pub fn is_idle(&self) -> bool {
        self.engines == 0
            && self.voices == 0
            && self.devices == 0
            && self.loaded_clips == 0
            && self.resident_bytes == 0
    }
}

#[derive(Default)]
pub struct SharedCounters {
    workers: AtomicUsize,
    engines: AtomicUsize,
    voices: AtomicUsize,
    devices: AtomicUsize,
    loaded_clips: AtomicUsize,
    resident_bytes: AtomicU64,
    auditions: AtomicU64,
}

impl SharedCounters {
    pub fn read(&self) -> PreviewCounters {
        PreviewCounters {
            workers: self.workers.load(Ordering::Acquire),
            engines: self.engines.load(Ordering::Acquire),
            voices: self.voices.load(Ordering::Acquire),
            devices: self.devices.load(Ordering::Acquire),
            loaded_clips: self.loaded_clips.load(Ordering::Acquire),
            resident_bytes: self.resident_bytes.load(Ordering::Acquire),
            auditions: self.auditions.load(Ordering::Acquire),
        }
    }

    fn publish(&self, engine: Option<&Engine>) {
        let held = engine.map(Engine::holds).unwrap_or_default();
        self.engines
            .store(usize::from(engine.is_some()), Ordering::Release);
        self.voices.store(held.voices, Ordering::Release);
        self.devices.store(held.devices, Ordering::Release);
        self.loaded_clips
            .store(held.loaded_clips, Ordering::Release);
        self.resident_bytes
            .store(held.resident_bytes, Ordering::Release);
    }
}

/// What to audition.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Subject {
    /// The asset is a sound file.
    Clip,
    /// The asset is an event document, which names its clips.
    Event,
}

pub(super) struct Open {
    pub(super) request: u64,
    pub(super) project: PathBuf,
    pub(super) path: String,
    pub(super) subject: Subject,
    pub(super) output: PreviewOutput,
}

pub(super) enum Command {
    Open(Open),
    /// The answer to `Report::Resolve`: the project path of the asset.
    Resolved {
        request: u64,
        path: Result<String, String>,
    },
    Release(u64),
    #[cfg(test)]
    Panic,
}

#[derive(Debug, PartialEq)]
pub(super) enum Report {
    Ready {
        request: u64,
        detail: String,
        message: String,
    },
    Failed {
        request: u64,
        error: String,
    },
    /// An event names a clip by asset id, and only the session thread can ask
    /// the editor where that is.
    Resolve {
        request: u64,
        reference: String,
    },
}

/// The running thread, from the provider's side.
pub(super) struct PreviewWorker {
    commands: Option<Sender<Command>>,
    reports: Receiver<Report>,
    stopped: Receiver<()>,
}

impl PreviewWorker {
    /// Start the thread. While `playing` holds, it plays nothing: the game has
    /// the output.
    pub(super) fn spawn(
        counters: Arc<SharedCounters>,
        playing: Arc<AtomicBool>,
    ) -> Result<Self, String> {
        let (commands, command_rx) = mpsc::channel();
        let (report_tx, reports) = mpsc::channel();
        let (stopped_tx, stopped) = mpsc::channel();
        counters.workers.fetch_add(1, Ordering::AcqRel);
        let alive = Alive {
            counters: counters.clone(),
            _stopped: stopped_tx,
        };
        thread::Builder::new()
            .name("acacia-audio-preview".to_owned())
            .spawn(move || {
                let _alive = alive;
                Auditions {
                    reports: report_tx,
                    counters,
                    playing,
                    engine: None,
                    waiting: None,
                }
                .run(command_rx);
            })
            .map_err(|error| format!("Could not start the audio preview thread: {error}"))?;
        Ok(Self {
            commands: Some(commands),
            reports,
            stopped,
        })
    }

    /// Whether the thread took the command. It only refuses once it has died.
    pub(super) fn send(&self, command: Command) -> bool {
        self.commands
            .as_ref()
            .is_some_and(|commands| commands.send(command).is_ok())
    }

    /// The next report, without waiting. `Err` means the thread has died.
    pub(super) fn report(&self) -> Result<Option<Report>, ()> {
        match self.reports.try_recv() {
            Ok(report) => Ok(Some(report)),
            Err(mpsc::TryRecvError::Empty) => Ok(None),
            Err(mpsc::TryRecvError::Disconnected) => Err(()),
        }
    }
}

impl Drop for PreviewWorker {
    fn drop(&mut self) {
        drop(self.commands.take());
        let _ = self.stopped.recv_timeout(STOP_WAIT);
    }
}

/// Says the thread is gone however it ended, a panic included.
struct Alive {
    counters: Arc<SharedCounters>,
    _stopped: Sender<()>,
}

impl Drop for Alive {
    fn drop(&mut self) {
        self.counters.publish(None);
        self.counters.workers.fetch_sub(1, Ordering::AcqRel);
    }
}

/// An event waiting to hear where its clip is.
struct Waiting {
    request: u64,
    project: PathBuf,
    note: String,
    output: PreviewOutput,
}

struct Auditions {
    reports: Sender<Report>,
    counters: Arc<SharedCounters>,
    playing: Arc<AtomicBool>,
    engine: Option<Engine>,
    waiting: Option<Waiting>,
}

impl Auditions {
    fn run(mut self, commands: Receiver<Command>) {
        loop {
            let command = if self.engine.is_some() {
                match commands.recv_timeout(TICK) {
                    Ok(command) => Some(command),
                    Err(RecvTimeoutError::Timeout) => None,
                    Err(RecvTimeoutError::Disconnected) => return,
                }
            } else {
                match commands.recv() {
                    Ok(command) => Some(command),
                    Err(_) => return,
                }
            };
            if let Some(command) = command {
                self.handle(command);
            }
            self.look_after();
            self.counters.publish(self.engine.as_ref());
        }
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::Open(open) => self.open(open),
            Command::Resolved { request, path } => {
                let Some(waiting) = self.waiting.take_if(|waiting| waiting.request == request)
                else {
                    return;
                };
                match path {
                    Ok(path) => {
                        let file = waiting.project.join(&path);
                        self.audition(
                            request,
                            &file,
                            format!("{} {}", path, waiting.note),
                            waiting.output,
                        );
                    }
                    Err(error) => self.fail(request, error),
                }
            }
            Command::Release(request) => {
                self.waiting.take_if(|waiting| waiting.request == request);
                self.engine.take_if(|engine| engine.request == request);
            }
            #[cfg(test)]
            Command::Panic => panic!("the test asked for this"),
        }
    }

    fn open(&mut self, open: Open) {
        self.engine = None;
        self.waiting = None;
        let file = open.project.join(&open.path);
        match open.subject {
            Subject::Clip => self.audition(open.request, &file, String::new(), open.output),
            Subject::Event => self.open_event(open, &file),
        }
    }

    fn open_event(&mut self, open: Open, file: &Path) {
        let definition = std::fs::read_to_string(file)
            .map_err(|error| format!("{}: {error}", open.path))
            .and_then(|text| {
                parse_document::<AudioEventDefinition>(&text)
                    .map_err(|error| format!("{}: {error}", open.path))
            });
        let definition = match definition {
            Ok(definition) => definition,
            Err(error) => return self.fail(open.request, error),
        };
        let (reference, note) = match audition_clip(&definition.instrument) {
            Ok(audition) => audition,
            Err(reason) => return self.ready(open.request, definition.name, reason.to_owned()),
        };
        match clip_reference(reference) {
            ClipReference::Project(path) => {
                let file = open.project.join(path);
                self.audition(open.request, &file, format!("{path} {note}"), open.output);
            }
            ClipReference::Asset(id) => {
                self.waiting = Some(Waiting {
                    request: open.request,
                    project: open.project,
                    note,
                    output: open.output,
                });
                let _ = self.reports.send(Report::Resolve {
                    request: open.request,
                    reference: id.to_owned(),
                });
            }
            ClipReference::Elsewhere => self.ready(
                open.request,
                definition.name,
                format!("'{reference}' is not in this project, so it cannot be auditioned here."),
            ),
        }
    }

    /// Load the clip and play it once, if there is an output to play it on.
    fn audition(&mut self, request: u64, file: &Path, note: String, output: PreviewOutput) {
        if self.playing.load(Ordering::Acquire) {
            self.ready(
                request,
                String::new(),
                "Previews wait while the game plays. Select this asset again after Stop."
                    .to_owned(),
            );
            return;
        }
        match Engine::start(request, file, output) {
            Ok(Started::Playing { engine, detail }) => {
                self.engine = Some(*engine);
                self.counters.auditions.fetch_add(1, Ordering::AcqRel);
                // Before the report, so that whoever hears it sees the engine.
                self.counters.publish(self.engine.as_ref());
                let message = if note.is_empty() {
                    "Playing once.".to_owned()
                } else {
                    format!("Playing {}", note.trim_end())
                };
                self.ready(request, detail, message);
            }
            Ok(Started::Silent { detail, reason }) => {
                self.ready(request, detail, format!("No sound: {reason}"));
            }
            Err(error) => self.fail(request, format!("{}: {error}", file.display())),
        }
    }

    /// Give up the output while the game plays, and the engine once its voice
    /// has played out.
    fn look_after(&mut self) {
        if self.playing.load(Ordering::Acquire) {
            self.engine = None;
            return;
        }
        if self.engine.as_mut().is_some_and(|engine| !engine.pump()) {
            self.engine = None;
        }
    }

    fn ready(&self, request: u64, detail: String, message: String) {
        let _ = self.reports.send(Report::Ready {
            request,
            detail,
            message,
        });
    }

    fn fail(&self, request: u64, error: String) {
        let _ = self.reports.send(Report::Failed { request, error });
    }
}

enum Started {
    Playing { engine: Box<Engine>, detail: String },
    Silent { detail: String, reason: String },
}

#[derive(Default)]
struct Held {
    voices: usize,
    devices: usize,
    loaded_clips: usize,
    resident_bytes: u64,
}

/// One audition: its own audio engine, with one clip loaded and one voice.
struct Engine {
    request: u64,
    app: App,
    voice: VoiceId,
    manual: bool,
    rendered_at: Instant,
}

impl Engine {
    fn start(request: u64, file: &Path, output: PreviewOutput) -> Result<Started, String> {
        let codec = codec_of(file)?;
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_resource(output.config());
        app.add_plugin(AudioPlugin::without_output());

        let clip = {
            let state = app.world.resource::<AudioState>();
            let banks = state.banks();
            let bank = banks.create(BANK).map_err(|error| error.to_string())?;
            banks
                .load_clip(
                    bank,
                    CLIP,
                    StreamSource::Path(Arc::from(file)),
                    AudioBankLoadOptions {
                        codec,
                        load_type: AudioClipLoadType::Streaming,
                        max_frames: SCAN_FRAMES,
                    },
                )
                .map_err(|error| error.to_string())?;
            banks
                .asset::<AudioClip>(bank, CLIP)
                .map_err(|error| error.to_string())?
                .get()
                .ok_or_else(|| "The clip loaded but holds no sound.".to_owned())?
        };
        let detail = clip_detail(&clip);

        let manual = output == PreviewOutput::Manual;
        if !manual
            && let Err(error) = switch_audio_output_mode(&mut app.world, AudioOutputMode::Realtime)
        {
            return Ok(Started::Silent {
                detail,
                reason: error.to_string(),
            });
        }
        let voice = app
            .world
            .resource_mut::<AudioState>()
            .play(&clip, &PlayOptions::default())
            .map_err(|error| error.to_string())?;
        Ok(Started::Playing {
            engine: Box::new(Self {
                request,
                app,
                voice,
                manual,
                rendered_at: Instant::now(),
            }),
            detail,
        })
    }

    /// Run the engine's frame, and whether the voice is still going.
    fn pump(&mut self) -> bool {
        if self.manual {
            let state = self.app.world.resource::<AudioState>();
            let rate = f64::from(state.clock_handle().sample_rate());
            let frames = (self.rendered_at.elapsed().as_secs_f64() * rate) as usize;
            self.rendered_at = Instant::now();
            if state.render(frames).is_err() {
                return false;
            }
            drop(state);
        }
        self.app.update();
        self.app
            .world
            .resource::<AudioState>()
            .voice_state(self.voice)
            != VoiceState::Inactive
    }

    fn holds(&self) -> Held {
        let state = self.app.world.resource::<AudioState>();
        let mixer = self.app.world.resource::<AudioMixer>();
        let inspection = AudioInspection::capture(&state, &mixer, None, None);
        Held {
            voices: inspection.voices.len(),
            devices: usize::from(state.output_mode() == Some(AudioOutputMode::Realtime)),
            loaded_clips: inspection.bank_assets.len(),
            resident_bytes: inspection.sample_memory.resident_bytes(),
        }
    }
}

fn clip_detail(clip: &AudioClip) -> String {
    format!(
        "{:.2} s, {} Hz, {} channel{}",
        clip.duration,
        clip.sample_rate,
        clip.channels,
        if clip.channels == 1 { "" } else { "s" },
    )
}

fn codec_of(file: &Path) -> Result<AudioCodec, String> {
    let extension = file
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase();
    match extension.as_str() {
        "wav" => Ok(AudioCodec::Wav),
        "ogg" => Ok(AudioCodec::Vorbis),
        "opus" => Ok(AudioCodec::Opus),
        "flac" => Ok(AudioCodec::Flac),
        "qoa" => Ok(AudioCodec::Qoa),
        "mp3" => Ok(AudioCodec::Mp3),
        _ => Err(format!(
            "'.{extension}' is not a sound file this editor plays."
        )),
    }
}

/// The clip an instrument auditions with and how to say so, or why it has none.
fn audition_clip(instrument: &Instrument) -> Result<(&str, String), &'static str> {
    let clips: &[String] = match instrument {
        Instrument::Single { clip } => std::slice::from_ref(clip),
        Instrument::Multi { clips, .. } | Instrument::Scatterer { clips, .. } => clips,
        _ => return Err("This event plays no clip of its own, so there is nothing to audition."),
    };
    match clips {
        [] => Err("This event names no clips, so there is nothing to audition."),
        [clip] => Ok((clip, "once.".to_owned())),
        [clip, rest @ ..] => Ok((
            clip,
            format!("once, the first of {} clips.", rest.len() + 1),
        )),
    }
}

enum ClipReference<'a> {
    Project(&'a str),
    Asset(&'a str),
    Elsewhere,
}

fn clip_reference(reference: &str) -> ClipReference<'_> {
    if reference.starts_with("pkg://") || reference.starts_with("builtin://") {
        return ClipReference::Elsewhere;
    }
    match reference.strip_prefix("project://") {
        Some(path) => ClipReference::Project(path.split('#').next().unwrap_or(path)),
        None => ClipReference::Asset(reference),
    }
}
