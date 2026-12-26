//! What a scrub sounds like: a short grain of a clip's sound from the place under
//! the playhead, in an engine that goes when the grain is over.
//!
//! A descriptor samples on the session thread with the session borrowed and hears
//! nothing about the end of a scrub. So the sampling only posts a grain, and a
//! worker thread plays it and lets go by itself: an idle scrub holds no engine,
//! clip, voice or device.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_audio::{
    Audio, AudioClip, AudioClipLoadType, AudioFade, AudioInspection, AudioMixer, AudioMixerSettings, AudioOutputMode,
    AudioPlayOptions, AudioPlaybackState, AudioVoiceId, engine::AudioState,
};
use acacia_editor_rs::{EditorContext, EditorEventKind};

use acacia_audio_session_editor::document::host;
use acacia_audio_session_editor::output::{PreviewOutput, load_single_clip, preview_output};

const BANK: &str = "timeline-scrub";
const CLIP: &str = "clip";

/// How long a grain sounds, counted from its first sound.
pub(super) const GRAIN: Duration = Duration::from_millis(120);
/// How long a stream gets to make that first sound.
const STREAM_PATIENCE: Duration = Duration::from_secs(1);
/// What lets a grain go without a click, and how long that may take.
const CUT: AudioFade = AudioFade::linear(0.005);
const LINGER: Duration = Duration::from_millis(100);
/// How often a worker with a grain sounding runs its engines.
const TICK: Duration = Duration::from_millis(10);

thread_local! {
    /// The scrub of the session on this thread, which outlives its code so a test
    /// can see what a stopped one left behind.
    static SESSION: Session = Session::default();
}

#[derive(Default)]
struct Session {
    status: Arc<Mutex<ScrubStatus>>,
    scrub: RefCell<Option<Scrub>>,
}

/// What the scrub holds right now, and what it has played.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct ScrubStatus {
    /// One thread after the first grain, until the session stops.
    pub workers: usize,
    pub engines: usize,
    pub voices: usize,
    pub devices: usize,
    pub loaded_clips: usize,
    pub resident_bytes: u64,
    /// Accepted grains the worker has not yet published a result for.
    pub pending_grains: u64,
    /// Every grain asked of a worker that it got to, which only grows.
    pub grains: u64,
    /// Frames rendered without a device, which only grows.
    pub rendered_frames: u64,
    /// The loudest sample of the newest grains rendered without a device.
    pub peak: f32,
    /// Why the newest grain could not play.
    pub message: Option<String>,
}

impl ScrubStatus {
    /// Nothing is queued, playing, loaded or open.
    pub fn is_idle(&self) -> bool {
        self.pending_grains == 0
            && self.engines == 0
            && self.voices == 0
            && self.devices == 0
            && self.loaded_clips == 0
            && self.resident_bytes == 0
    }
}

/// What this session's scrub holds. Call on the session thread.
pub fn scrub_status() -> ScrubStatus {
    SESSION.with(|session| lock(&session.status).clone())
}

struct Scrub {
    project: PathBuf,
    /// Project paths by asset id, the only form a clip names its sound by.
    sounds: HashMap<String, String>,
    subscription: Option<u64>,
    worker: Option<Worker>,
    /// The last place sampled per sound.
    heard: HashMap<String, f32>,
}

/// Start following the project's sounds. Call with the editor's context current.
pub(super) fn attach() {
    detach();
    let Ok(context) = EditorContext::current() else {
        return;
    };
    let Some(project) = context.project_root().map(Path::to_owned) else {
        return;
    };
    let subscription = context
        .events
        .subscribe(EditorEventKind::AssetsChanged, |_| refresh())
        .ok();
    install(project, project_sounds(), subscription);
}

/// Let go of the worker and whatever it holds.
pub(super) fn detach() {
    let scrub = SESSION.with(|session| session.scrub.borrow_mut().take());
    if let Some(id) = scrub.as_ref().and_then(|scrub| scrub.subscription)
        && let Ok(context) = EditorContext::current()
    {
        context.events.unsubscribe(id);
    }
}

pub(super) fn install(project: PathBuf, sounds: HashMap<String, String>, subscription: Option<u64>) {
    let scrub = Scrub {
        project,
        sounds,
        subscription,
        worker: None,
        heard: HashMap::new(),
    };
    let previous = SESSION.with(|session| session.scrub.borrow_mut().replace(scrub));
    drop(previous);
}

fn project_sounds() -> HashMap<String, String> {
    host::assets_under("assets")
        .unwrap_or_default()
        .into_iter()
        .map(|asset| (asset.id, asset.path))
        .collect()
}

fn refresh() {
    let sounds = project_sounds();
    SESSION.with(|session| {
        if let Some(scrub) = session.scrub.borrow_mut().as_mut() {
            scrub.sounds = sounds;
            scrub.heard.clear();
        }
    });
}

/// The name of the file a clip's sound id stands for.
pub(super) fn sound_name(sound: &str) -> Option<String> {
    SESSION.with(|session| {
        let scrub = session.scrub.borrow();
        let path = scrub.as_ref()?.sounds.get(sound)?;
        let stem = Path::new(path).file_stem()?;
        Some(stem.to_string_lossy().into_owned())
    })
}

/// Sound `at` seconds into a clip's sound. A sound the project does not have is
/// silent here: the inspector already shows its id for a name.
pub(super) fn hear(sound: &str, at: f32) {
    SESSION.with(|session| {
        let mut scrub = session.scrub.borrow_mut();
        let Some(scrub) = scrub.as_mut() else {
            return;
        };
        let Some(path) = scrub.sounds.get(sound) else {
            return;
        };
        // A redraw samples a resting playhead again, with nothing new to say.
        if scrub.heard.insert(sound.to_owned(), at) == Some(at) {
            return;
        }
        let grain = Grain {
            file: scrub.project.join(path),
            at,
            output: preview_output(),
        };
        let worker = scrub
            .worker
            .get_or_insert_with(|| Worker::spawn(session.status.clone()));
        if !worker.post(grain) {
            scrub.worker = None;
        }
    });
}

pub(super) struct Grain {
    pub(super) file: PathBuf,
    pub(super) at: f32,
    pub(super) output: PreviewOutput,
}

/// The newest grain of each sound. Overlapping clips sound together, and a place
/// the playhead has already left is not worth opening.
pub(super) fn newest_of_each(grains: Vec<Grain>) -> Vec<Grain> {
    let mut seen = HashSet::new();
    let mut newest: Vec<Grain> = grains
        .into_iter()
        .rev()
        .filter(|grain| seen.insert(grain.file.clone()))
        .collect();
    newest.reverse();
    newest
}

pub(super) struct Worker {
    grains: Option<Sender<Grain>>,
    thread: Option<JoinHandle<()>>,
    status: Arc<Mutex<ScrubStatus>>,
}

impl Worker {
    pub(super) fn spawn(status: Arc<Mutex<ScrubStatus>>) -> Self {
        let (grains, receiver) = channel();
        lock(&status).workers += 1;
        let shared = status.clone();
        Self {
            grains: Some(grains),
            thread: Some(thread::spawn(move || run(receiver, shared))),
            status,
        }
    }

    /// Whether the worker is still there to take it.
    pub(super) fn post(&self, grain: Grain) -> bool {
        // Publication takes the same lock, so it cannot acknowledge a request
        // before it is counted, even if the worker receives it immediately.
        let mut status = lock(&self.status);
        let sent = self.grains.as_ref().is_some_and(|grains| grains.send(grain).is_ok());
        if sent {
            status.pending_grains += 1;
        }
        sent
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.grains = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
        lock(&self.status).workers -= 1;
    }
}

fn run(grains: Receiver<Grain>, status: Arc<Mutex<ScrubStatus>>) {
    let mut open: Vec<OpenSound> = Vec::new();
    loop {
        let first = if open.is_empty() {
            match grains.recv() {
                Ok(grain) => Some(grain),
                Err(_) => break,
            }
        } else {
            match grains.recv_timeout(TICK) {
                Ok(grain) => Some(grain),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => break,
            }
        };
        let asked: Vec<Grain> = first.into_iter().chain(grains.try_iter()).collect();
        let mut pass = Pass {
            asked: asked.len() as u64,
            ..Pass::default()
        };
        for grain in newest_of_each(asked) {
            pass.message = start(&mut open, &grain).err();
        }
        open.retain_mut(|sound| sound.pump(&mut pass.rendered));
        publish(&status, &open, pass);
    }
    open.clear();
    publish(&status, &open, Pass::default());
}

fn start(open: &mut Vec<OpenSound>, grain: &Grain) -> Result<(), String> {
    if let Some(index) = open.iter().position(|sound| sound.file == grain.file) {
        if open[index].output == grain.output {
            return open[index].play(grain.at);
        }
        open.remove(index);
    }
    let mut sound = OpenSound::open(&grain.file, grain.output)?;
    sound.play(grain.at)?;
    open.push(sound);
    Ok(())
}

/// What one pass of the worker did, published with what it holds so a reader never
/// sees a grain counted and the engine it opened missing.
#[derive(Default)]
struct Pass {
    asked: u64,
    message: Option<String>,
    rendered: Rendered,
}

fn publish(status: &Mutex<ScrubStatus>, open: &[OpenSound], pass: Pass) {
    let mut status = lock(status);
    status.engines = open.len();
    (status.voices, status.devices, status.loaded_clips) = (0, 0, 0);
    status.resident_bytes = 0;
    for sound in open {
        sound.hold(&mut status);
    }
    if pass.asked > 0 {
        status.pending_grains -= pass.asked;
        status.grains += pass.asked;
        status.message = pass.message;
        status.peak = 0.0;
    }
    status.rendered_frames += pass.rendered.frames;
    status.peak = status.peak.max(pass.rendered.peak);
}

#[derive(Default)]
struct Rendered {
    frames: u64,
    peak: f32,
}

impl Rendered {
    fn add(&mut self, output: &[f32], frames: usize) {
        self.frames += frames as u64;
        self.peak = output.iter().fold(self.peak, |peak, sample| peak.max(sample.abs()));
    }
}

/// One sound in an engine of its own, playing at most one voice.
pub(super) struct OpenSound {
    file: PathBuf,
    output: PreviewOutput,
    app: App,
    pub(super) clip: Arc<AudioClip>,
    voice: Option<AudioVoiceId>,
    rendered_at: Instant,
    /// Frames rendered in the current stage when output is manual.
    stage_frames: u64,
    /// When the voice's current stage is over when output is realtime.
    until: Instant,
    sounded: bool,
    released: bool,
}

impl OpenSound {
    pub(super) fn open(file: &Path, output: PreviewOutput) -> Result<Self, String> {
        let mut app = output.engine(AudioMixerSettings::default());
        let clip = {
            let audio = app.world.resource::<Audio>();
            load_single_clip(
                AudioState::of(&audio),
                BANK,
                CLIP,
                file,
                AudioClipLoadType::Streaming,
                u64::from(u32::MAX),
            )
            .map_err(|error| error.to_string())?
        };
        output.open(&mut app).map_err(|error| error.to_string())?;
        let now = Instant::now();
        Ok(Self {
            file: file.to_owned(),
            output,
            app,
            clip,
            voice: None,
            rendered_at: now,
            stage_frames: 0,
            until: now,
            sounded: false,
            released: false,
        })
    }

    /// Start `at` seconds in, in place of any grain still sounding.
    pub(super) fn play(&mut self, at: f32) -> Result<(), String> {
        let mut audio = self.app.world.resource_mut::<Audio>();
        let state = AudioState::of_mut(&mut audio);
        if let Some(voice) = self.voice.take() {
            state.stop(voice, CUT).map_err(|error| error.to_string())?;
        }
        let options = AudioPlayOptions {
            start_time: at,
            ..AudioPlayOptions::default()
        };
        let voice = state.play(&self.clip, &options).map_err(|error| error.to_string())?;
        let now = Instant::now();
        self.voice = Some(voice);
        self.rendered_at = now;
        self.stage_frames = 0;
        self.until = now + STREAM_PATIENCE;
        self.sounded = false;
        self.released = false;
        Ok(())
    }

    /// Run the engine at the pace of a device, and whether the grain has more to
    /// do. Without a device the output is rendered here.
    fn pump(&mut self, rendered: &mut Rendered) -> bool {
        if self.is_manual() {
            let audio = self.app.world.resource::<Audio>();
            let state = AudioState::of(&audio);
            let rate = f64::from(state.clock_handle().sample_rate());
            let buffer_size = self.app.world.resource::<AudioMixerSettings>().buffer_size as usize;
            // Manual output discards PCM. Keep catch-up work to one buffer so
            // a slow worker still honours the grain's duration and stops.
            let frames = ((self.rendered_at.elapsed().as_secs_f64() * rate) as usize).min(buffer_size);
            if frames > 0 {
                self.rendered_at = Instant::now();
            }
            match state.render(frames) {
                Ok(output) => {
                    rendered.add(&output, frames);
                    self.stage_frames = self.stage_frames.saturating_add(frames as u64);
                }
                Err(_) => return false,
            }
        }
        self.app.update();
        self.advance()
    }

    /// Move the grain on: from waiting for a stream, to sounding, to letting go.
    fn advance(&mut self) -> bool {
        let Some(voice) = self.voice else {
            return false;
        };
        let now = Instant::now();
        let (active, rate, played) = {
            let audio = self.app.world.resource::<Audio>();
            let state = AudioState::of(&audio);
            let active = state.voice_state(voice) != AudioPlaybackState::Inactive;
            let rate = state.clock_handle().sample_rate();
            let played = state
                .voice_monitor(voice)
                .map(|monitor| monitor.played_seconds())
                .filter(|played| *played > 0.0);
            (active, rate, played)
        };
        if !active {
            return false;
        }
        if !self.sounded
            && let Some(played) = played
        {
            self.sounded = true;
            self.until = now + GRAIN;
            self.stage_frames = (played * f64::from(rate)).round() as u64;
        }
        if !self.stage_expired(now, rate) {
            return true;
        }
        if self.released {
            return false;
        }
        self.released = true;
        self.until = now + LINGER;
        self.stage_frames = 0;
        let mut audio = self.app.world.resource_mut::<Audio>();
        AudioState::of_mut(&mut audio).stop(voice, CUT).is_ok()
    }

    fn is_manual(&self) -> bool {
        self.output == PreviewOutput::Manual
    }

    fn stage_expired(&self, now: Instant, rate: u32) -> bool {
        if !self.is_manual() {
            return now >= self.until;
        }
        let limit = if self.released {
            LINGER
        } else if self.sounded {
            GRAIN
        } else {
            STREAM_PATIENCE
        };
        self.stage_frames >= duration_frames(limit, rate)
    }

    /// Render by hand and run the frame the render asks for, for a test that reads
    /// what comes out. Manual rendering drives stream decoding synchronously.
    #[cfg(test)]
    pub(super) fn render(&mut self, frames: usize) -> Vec<f32> {
        let output = AudioState::of(&self.app.world.resource::<Audio>())
            .render(frames)
            .unwrap();
        self.app.update();
        output
    }

    /// Whether the voice has reached its end, for a test.
    #[cfg(test)]
    pub(super) fn voice_ended(&self) -> bool {
        self.voice.is_none_or(|voice| {
            AudioState::of(&self.app.world.resource::<Audio>()).voice_state(voice) == AudioPlaybackState::Inactive
        })
    }

    fn hold(&self, status: &mut ScrubStatus) {
        let audio = self.app.world.resource::<Audio>();
        let state = AudioState::of(&audio);
        let mixer = self.app.world.resource::<AudioMixer>();
        let inspection = AudioInspection::capture(state, &mixer, None, None);
        status.voices += inspection.voices.len();
        status.devices += usize::from(state.output_mode() == Some(AudioOutputMode::Realtime));
        status.loaded_clips += inspection.bank_assets.len();
        status.resident_bytes += inspection.sample_memory.resident_bytes();
    }
}

fn duration_frames(duration: Duration, rate: u32) -> u64 {
    (duration.as_secs_f64() * f64::from(rate)).ceil() as u64
}

fn lock(status: &Mutex<ScrubStatus>) -> std::sync::MutexGuard<'_, ScrubStatus> {
    status.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
#[path = "../tests/timeline_scrub.rs"]
mod tests;
