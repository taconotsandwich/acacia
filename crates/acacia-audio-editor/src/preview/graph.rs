//! Live audition of an Audio Graph, in an audio engine of its own. Each saved
//! version compiles and prepares off to the side; the running voice moves to it
//! through the runtime's graph replacement, so anything that cannot play leaves
//! the running graph as it is, sounding.

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_audio::source_graph::authoring::AudioGraphCompiler;
use acacia_audio::stream::source::StreamSource;
use acacia_audio::{
    AudioBackend, AudioBankLoadOptions, AudioClip, AudioClipLoadType, AudioCodec, AudioConfig,
    AudioOutputMode, AudioPlugin, AudioState, Fade, GraphReplacementState, PlayOptions,
    SourceGraph, SourceGraphDefinition, SourceGraphOptions, VoiceId, VoiceState,
    switch_audio_output_mode,
};
use acacia_graph::{DiagnosticSeverity, GraphCompileFailure, GraphDocument};
use acacia_loader::AssetLoaderPlugin;

use super::{PreviewOutput, SESSION};

const BANK: &str = "graph-audition";
const SCAN_FRAMES: u64 = u32::MAX as u64;
const CROSSFADE: Fade = Fade::linear(0.02);
const TICK: Duration = Duration::from_millis(20);
const STOP_WAIT: Duration = Duration::from_secs(2);

/// One version of a graph, compiled and ready to prepare: its definition, and
/// the sound file behind each asset it names.
pub struct AuditionProgram {
    definition: SourceGraphDefinition,
    clips: HashMap<String, PathBuf>,
}

/// Compile `graph` as the import would, with `locate` finding the file of each
/// asset it names. Fails with the compiler's first error.
pub fn compile_audition(
    graph: &GraphDocument,
    mut locate: impl FnMut(&str) -> Result<PathBuf, String>,
) -> Result<AuditionProgram, String> {
    let output = AudioGraphCompiler::new()
        .compile_any_asset(graph)
        .map_err(first_error)?;
    let definition = SourceGraphDefinition::from_runtime_bytes(&output.bytes)
        .map_err(|error| error.to_string())?;
    let mut clips = HashMap::new();
    for key in definition.asset_references() {
        clips.insert(key.to_owned(), locate(key)?);
    }
    Ok(AuditionProgram { definition, clips })
}

fn first_error(failure: GraphCompileFailure) -> String {
    failure
        .diagnostics
        .iter()
        .find(|diagnostic| diagnostic.severity == DiagnosticSeverity::Error)
        .map_or(failure.message.clone(), |diagnostic| {
            format!("{}: {}", diagnostic.code, diagnostic.message)
        })
}

/// One audition's engine, its voice and the version it is playing.
pub(crate) struct AuditionEngine {
    app: App,
    manual: bool,
    rendered_at: Instant,
    bank: acacia_audio::AudioBankId,
    clips: HashMap<String, Arc<AudioClip>>,
    voice: Option<VoiceId>,
    replacing: bool,
    /// The newest version submitted while a replacement drained. Only one may
    /// drain at a time, and the versions in between have no one to hear them.
    waiting: Option<AuditionProgram>,
    version: u32,
    kept: Option<String>,
}

impl AuditionEngine {
    pub(crate) fn start(output: PreviewOutput) -> Result<Self, String> {
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_resource(output_config(output));
        app.add_plugin(AudioPlugin::without_output());
        let bank = app
            .world
            .resource::<AudioState>()
            .banks()
            .create(BANK)
            .map_err(|error| error.to_string())?;
        let manual = output == PreviewOutput::Manual;
        if !manual {
            switch_audio_output_mode(&mut app.world, AudioOutputMode::Realtime)
                .map_err(|error| error.to_string())?;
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
            self.app.world.resource::<AudioState>().voice_state(*voice) != VoiceState::Inactive
        });
        let state = self.app.world.resource_mut::<AudioState>();
        match playing {
            Some(voice) => {
                state
                    .replace_graph(voice, &graph, 0, CROSSFADE)
                    .map_err(|error| error.to_string())?;
                self.replacing = true;
            }
            None => {
                let voice = state
                    .play(&graph, &PlayOptions::default())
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

    fn prepare(&mut self, program: &AuditionProgram) -> Result<SourceGraph, String> {
        for (key, file) in &program.clips {
            if !self.clips.contains_key(key) {
                let clip = self.load_clip(key, file)?;
                self.clips.insert(key.clone(), clip);
            }
        }
        let state = self.app.world.resource::<AudioState>();
        let clips = &self.clips;
        program
            .definition
            .prepare(
                &state.memory(),
                state.processors().ok(),
                state.clock_handle().sample_rate(),
                SourceGraphOptions::default(),
                |key| clips.get(key).cloned(),
            )
            .map_err(|error| error.to_string())
    }

    fn load_clip(&self, key: &str, file: &Path) -> Result<Arc<AudioClip>, String> {
        let state = self.app.world.resource::<AudioState>();
        let banks = state.banks();
        banks
            .load_clip(
                self.bank,
                key,
                StreamSource::Path(Arc::from(file)),
                AudioBankLoadOptions {
                    codec: codec_of(file)?,
                    load_type: AudioClipLoadType::Streaming,
                    max_frames: SCAN_FRAMES,
                },
            )
            .map_err(|error| format!("{}: {error}", file.display()))?;
        banks
            .asset::<AudioClip>(self.bank, key)
            .map_err(|error| error.to_string())?
            .get()
            .ok_or_else(|| format!("{} holds no sound.", file.display()))
    }

    /// Run the engine's frame, at the pace of a device when it has none.
    pub(crate) fn pump(&mut self) {
        if self.manual {
            let state = self.app.world.resource::<AudioState>();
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
        let state = self.app.world.resource::<AudioState>();
        if state.voice_state(voice) == VoiceState::Inactive {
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
        drop(state);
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
        let rendered = self
            .app
            .world
            .resource::<AudioState>()
            .render(frames)
            .unwrap();
        self.look_after_voice();
        rendered
    }
}

/// [`PreviewOutput`] as the engine's configuration, as the asset preview has it.
fn output_config(output: PreviewOutput) -> AudioConfig {
    AudioConfig {
        output_backend: (output == PreviewOutput::Unavailable).then_some(
            if cfg!(target_os = "windows") {
                AudioBackend::CoreAudio
            } else {
                AudioBackend::Wasapi
            },
        ),
        ..AudioConfig::default()
    }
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
    pub fn start() -> Result<Self, String> {
        let output = SESSION.with(|session| session.output.get());
        let (commands, inbox) = mpsc::channel();
        let (finished, stopped) = mpsc::channel();
        let status = Arc::new(Mutex::new("Starting.".to_owned()));
        let shared = status.clone();
        thread::Builder::new()
            .name("acacia-audio-graph-audition".to_owned())
            .spawn(move || {
                if catch_unwind(AssertUnwindSafe(|| run(output, &inbox, &shared))).is_err() {
                    publish(
                        &shared,
                        "The audition stopped: its engine failed.".to_owned(),
                    );
                }
                drop(finished);
            })
            .map_err(|error| error.to_string())?;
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
        self.status
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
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
