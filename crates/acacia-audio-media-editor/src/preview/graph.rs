//! Live audition of an Audio Graph, in an audio engine of its own. Each saved
//! version compiles and prepares off to the side; the running voice moves to it
//! through the runtime's graph replacement, so anything that cannot play leaves
//! the running graph as it is, sounding.

use std::collections::HashMap;
use std::fmt;
use std::io;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_audio::{
    Audio, AudioClip, AudioClipLoadType, AudioMixerSettings, AudioOutputMode, AudioPlayOptions, AudioPlaybackState,
    AudioSourceGraph, AudioSourceGraphDefinition, AudioVoiceId, Fade, GraphError, GraphReplacementState,
    SourceGraphOptions, engine::AudioState, switch_audio_output_mode,
};
use acacia_audio_source_graph::authoring::AudioGraphCompiler;
use acacia_core::DiagnosticSeverity;
use acacia_graph::{GraphCompileError, GraphDocument};

use acacia_audio_session_editor::output::{PreviewOutput, load_clip_into_bank, preview_output};

/// Failure when compiling a graph for audition or starting the audition worker.
#[derive(Debug)]
pub enum GraphAuditionError {
    Compile(GraphCompileError),
    InvalidDefinition(GraphError),
    MissingAsset {
        key: String,
    },
    LocateAsset {
        key: String,
        source: Box<dyn std::error::Error + Send + Sync>,
    },
    SpawnWorker(io::Error),
}

impl From<GraphError> for GraphAuditionError {
    fn from(error: GraphError) -> Self {
        Self::InvalidDefinition(error)
    }
}

impl From<io::Error> for GraphAuditionError {
    fn from(error: io::Error) -> Self {
        Self::SpawnWorker(error)
    }
}

impl fmt::Display for GraphAuditionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Compile(failure) => write!(f, "{}", first_error(failure)),
            Self::InvalidDefinition(error) => write!(f, "{error}"),
            Self::MissingAsset { key } => write!(f, "The project has no asset {key}."),
            Self::LocateAsset { source, .. } => write!(f, "{source}"),
            Self::SpawnWorker(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for GraphAuditionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidDefinition(error) => Some(error),
            Self::LocateAsset { source, .. } => Some(source.as_ref()),
            Self::SpawnWorker(error) => Some(error),
            Self::Compile(_) | Self::MissingAsset { .. } => None,
        }
    }
}

const BANK: &str = "graph-audition";
const SCAN_FRAMES: u64 = u32::MAX as u64;
const CROSSFADE: Fade = Fade::linear(0.02);
const TICK: Duration = Duration::from_millis(20);
const STOP_WAIT: Duration = Duration::from_secs(2);

/// One version of a graph, compiled and ready to prepare: its definition, and
/// the sound file behind each asset it names.
pub struct AuditionProgram {
    definition: AudioSourceGraphDefinition,
    clips: HashMap<String, PathBuf>,
}

/// Compile `graph` as the import would, with `locate` finding the file of each
/// asset it names. Fails with the compiler's first error.
pub fn compile_audition(
    graph: &GraphDocument,
    mut locate: impl FnMut(&str) -> Result<PathBuf, Box<dyn std::error::Error + Send + Sync>>,
) -> Result<AuditionProgram, GraphAuditionError> {
    let output = AudioGraphCompiler::new()
        .compile_any_asset(graph)
        .map_err(GraphAuditionError::Compile)?;
    let definition =
        AudioSourceGraphDefinition::from_runtime_bytes(&output.bytes).map_err(GraphAuditionError::InvalidDefinition)?;
    let mut clips = HashMap::new();
    for key in definition.asset_references() {
        let path = locate(key).map_err(|source| GraphAuditionError::LocateAsset {
            key: key.to_owned(),
            source,
        })?;
        clips.insert(key.to_owned(), path);
    }
    Ok(AuditionProgram { definition, clips })
}

fn first_error(failure: &GraphCompileError) -> String {
    failure
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.severity == DiagnosticSeverity::Error)
        .map_or_else(
            || failure.message.clone(),
            |diagnostic| format!("{}: {}", diagnostic.code, diagnostic.message),
        )
}

/// One audition's engine, its voice and the version it is playing.
pub(crate) struct AuditionEngine {
    app: App,
    manual: bool,
    rendered_at: Instant,
    bank: acacia_audio::AudioBank,
    clips: HashMap<String, Arc<AudioClip>>,
    voice: Option<AudioVoiceId>,
    replacing: bool,
    /// The newest version submitted while a replacement drained. Only one may
    /// drain at a time, and the versions in between have no one to hear them.
    waiting: Option<AuditionProgram>,
    version: u32,
    kept: Option<String>,
}

impl AuditionEngine {
    pub(crate) fn start(output: PreviewOutput) -> Result<Self, String> {
        let mut app = output.engine(AudioMixerSettings::default());
        let bank = AudioState::of(&app.world.resource::<Audio>())
            .banks()
            .create(BANK)
            .map_err(|error| error.to_string())?;
        let manual = output == PreviewOutput::Manual;
        if !manual {
            switch_audio_output_mode(&mut app.world, AudioOutputMode::Realtime).map_err(|error| error.to_string())?;
        }
        Ok(Self {
            app,
            manual,
            rendered_at: Instant::now(),
            bank,
            clips: HashMap::new(),
            voice: None,
            replacing: false,
            waiting: None,
            version: 0,
            kept: None,
        })
    }

    /// Play `program`, in place of whatever is playing. An error leaves that
    /// sounding.
    pub(crate) fn submit(&mut self, program: AuditionProgram) -> Result<(), String> {
        if self.replacing {
            self.waiting = Some(program);
            return Ok(());
        }
        let graph = self.prepare(&program)?;
        let playing = self.voice.filter(|voice| {
            AudioState::of(&self.app.world.resource::<Audio>()).voice_state(*voice) != AudioPlaybackState::Inactive
        });
        let state = AudioState::of_mut(self.app.world.resource_mut::<Audio>());
        match playing {
            Some(voice) => {
                state
                    .replace_graph(voice, &graph, 0, CROSSFADE)
                    .map_err(|error| error.to_string())?;
                self.replacing = true;
            }
            None => {
                let voice = state
                    .play(&graph, &AudioPlayOptions::default())
                    .map_err(|error| error.to_string())?;
                self.voice = Some(voice);
                self.version += 1;
            }
        }
        self.kept = None;
        Ok(())
    }

    /// Say why the running graph stays.
    pub(crate) fn keep(&mut self, reason: String) {
        self.kept = Some(reason);
    }

    fn prepare(&mut self, program: &AuditionProgram) -> Result<AudioSourceGraph, String> {
        for (key, file) in &program.clips {
            if !self.clips.contains_key(key) {
                let clip = self.load_clip(key, file)?;
                self.clips.insert(key.clone(), clip);
            }
        }
        let audio = self.app.world.resource::<Audio>();
        let state = AudioState::of(&audio);
        let clips = &self.clips;
        program
            .definition
            .prepare(
                &state.memory(),
                state
                    .processors()
                    .ok()
                    .map(|processors| processors as &dyn acacia_audio_source_graph::AudioEffectLookup),
                state.clock_handle().sample_rate(),
                SourceGraphOptions::default(),
                |key| clips.get(key).cloned(),
            )
            .map_err(|error| error.to_string())
    }

    fn load_clip(&self, key: &str, file: &Path) -> Result<Arc<AudioClip>, String> {
        let audio = self.app.world.resource::<Audio>();
        load_clip_into_bank(
            AudioState::of(&audio),
            self.bank,
            key,
            file,
            AudioClipLoadType::Streaming,
            SCAN_FRAMES,
        )
        .map_err(|error| format!("{}: {error}", file.display()))
    }

    /// Run the engine's frame, at the pace of a device when it has none.
    pub(crate) fn pump(&mut self) {
        if self.manual {
            let audio = self.app.world.resource::<Audio>();
            let state = AudioState::of(&audio);
            let rate = f64::from(state.clock_handle().sample_rate());
            let frames = (self.rendered_at.elapsed().as_secs_f64() * rate) as usize;
            self.rendered_at = Instant::now();
            let _ = state.render(frames);
        }
        self.look_after_voice();
    }

    fn look_after_voice(&mut self) {
        self.app.update();
        let Some(voice) = self.voice else {
            return;
        };
        let audio = self.app.world.resource::<Audio>();
        let state = AudioState::of(&audio);
        if state.voice_state(voice) == AudioPlaybackState::Inactive {
            self.voice = None;
            self.replacing = false;
        } else if self.replacing {
            match state.graph_replacement_state(voice) {
                Ok(GraphReplacementState::Complete) => {
                    self.replacing = false;
                    self.version += 1;
                }
                Ok(GraphReplacementState::Rejected) => {
                    self.replacing = false;
                    self.kept = Some("the mixer refused the new version".to_owned());
                }
                Ok(_) => {}
                Err(_) => self.replacing = false,
            }
        }
        drop(audio);
        if self.replacing {
            return;
        }
        if let Some(program) = self.waiting.take()
            && let Err(reason) = self.submit(program)
        {
            self.kept = Some(reason);
        }
    }

    /// What the author reads about this audition.
    pub(crate) fn status(&self) -> String {
        match (self.voice, &self.kept) {
            (Some(_), Some(reason)) => format!("Kept the running graph: {reason}"),
            (Some(_), None) => format!("Playing version {}.", self.version),
            (None, Some(reason)) => format!("Nothing to play: {reason}"),
            (None, None) => "Finished.".to_owned(),
        }
    }

    #[cfg(test)]
    pub(crate) fn render(&mut self, frames: usize) -> Vec<f32> {
        let rendered = AudioState::of(&self.app.world.resource::<Audio>())
            .render(frames)
            .unwrap();
        self.look_after_voice();
        rendered
    }
}

enum Command {
    Play(AuditionProgram),
    Keep(String),
}

/// A running audition, on a thread of its own: the engine holds a device, and
/// the window's frames are not the device's. Dropping it stops the sound.
pub struct Audition {
    commands: Option<mpsc::Sender<Command>>,
    status: Arc<Mutex<String>>,
    stopped: mpsc::Receiver<()>,
}

impl Audition {
    /// Start an audition with nothing to play yet, on the session's output.
    /// Call on the session thread.
    pub fn start() -> Result<Self, GraphAuditionError> {
        let output = preview_output();
        let (commands, inbox) = mpsc::channel();
        let (finished, stopped) = mpsc::channel();
        let status = Arc::new(Mutex::new("Starting.".to_owned()));
        let shared = status.clone();
        thread::Builder::new()
            .name("acacia-audio-graph-audition".to_owned())
            .spawn(move || {
                if catch_unwind(AssertUnwindSafe(|| run(output, &inbox, &shared))).is_err() {
                    publish(&shared, "The audition stopped: its engine failed.".to_owned());
                }
                drop(finished);
            })
            .map_err(GraphAuditionError::SpawnWorker)?;
        Ok(Self {
            commands: Some(commands),
            status,
            stopped,
        })
    }

    pub fn submit(&self, program: AuditionProgram) {
        self.send(Command::Play(program));
    }

    /// Say that the newest version cannot play, and why.
    pub fn refuse(&self, reason: String) {
        self.send(Command::Keep(reason));
    }

    fn send(&self, command: Command) {
        if let Some(commands) = &self.commands {
            // A thread that has gone has left its status saying why.
            let _ = commands.send(command);
        }
    }

    pub fn status(&self) -> String {
        self.status.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }
}

impl Drop for Audition {
    fn drop(&mut self) {
        self.commands = None;
        let _ = self.stopped.recv_timeout(STOP_WAIT);
    }
}

fn publish(status: &Mutex<String>, text: String) {
    *status.lock().unwrap_or_else(PoisonError::into_inner) = text;
}

fn run(output: PreviewOutput, inbox: &mpsc::Receiver<Command>, status: &Mutex<String>) {
    let mut engine = match AuditionEngine::start(output) {
        Ok(engine) => engine,
        Err(reason) => {
            publish(status, format!("No sound: {reason}"));
            return;
        }
    };
    loop {
        match inbox.recv_timeout(TICK) {
            Ok(Command::Play(program)) => {
                if let Err(reason) = engine.submit(program) {
                    engine.keep(reason);
                }
            }
            Ok(Command::Keep(reason)) => engine.keep(reason),
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
        engine.pump();
        publish(status, engine.status());
    }
}

#[cfg(test)]
#[path = "../tests/preview/graph.rs"]
mod tests;
