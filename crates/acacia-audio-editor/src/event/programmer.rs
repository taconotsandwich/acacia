//! The audition of a programmer instrument: the event runs in an engine of its
//! own, asks for its sound through the runtime's request, and the clip bound in
//! the panel answers it. With nothing bound the request stays unanswered, which
//! is what a game that never answers would hear.
//!
//! Opening a device or a file takes as long as they like, so the engine lives on
//! a thread for exactly one audition. Ending the audition frees all of it.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::thread;
use std::time::{Duration, Instant};

use acacia_app::App;
use acacia_audio::stream::source::StreamSource;
use acacia_audio::{
    AudioBankLoadOptions, AudioClip, AudioClipLoadType, AudioCodec, AudioConfig,
    AudioEventDefinition, AudioEventId, AudioEvents, AudioNotice, AudioOutputMode, AudioPlugin,
    AudioState, EventState, Fade, Quantization, switch_audio_output_mode,
};
use acacia_editor_protocol::routes::api;
use acacia_editor_rs::{EditorContext, EditorEventKind, json};
use acacia_loader::AssetLoaderPlugin;

use crate::document::MIXER_SETTINGS_PATH;

use super::references::referenced_asset;

/// How often a running audition is looked after.
const TICK: Duration = Duration::from_millis(20);
/// How long ending waits for a device that will not close.
const STOP_WAIT: Duration = Duration::from_secs(2);
/// The most frames to scan for the length of a stream that does not say.
const SCAN_FRAMES: u64 = u32::MAX as u64;

/// Where an audition renders once it has a sound.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Output {
    Device,
    /// No device: the engine renders at the pace of one and drops the result.
    Manual,
}

/// What an audition has come to.
#[derive(Clone, Debug, PartialEq)]
pub(super) enum AuditionState {
    /// The request has not been made yet.
    Starting,
    /// The instrument asked for its sound and nothing answered.
    Unanswered,
    Playing,
    /// Playing, with nowhere to be heard, and why.
    Silent(String),
    Ended,
    Failed(String),
}

impl AuditionState {
    pub(super) fn text(&self) -> String {
        match self {
            Self::Starting => "Starting.".to_owned(),
            Self::Unanswered => {
                "The instrument asked for its sound and nothing answered. Bind a clip to answer it."
                    .to_owned()
            }
            Self::Playing => "Playing the bound clip.".to_owned(),
            Self::Silent(reason) => format!("Playing the bound clip silently: {reason}"),
            Self::Ended => "Ended.".to_owned(),
            Self::Failed(reason) => reason.clone(),
        }
    }

    pub(super) fn is_over(&self) -> bool {
        matches!(self, Self::Ended | Self::Failed(_))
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

fn load_clip(app: &App, file: &Path) -> Result<AudioClip, String> {
    let codec = codec_of(file)?;
    let state = app.world.resource::<AudioState>();
    let banks = state.banks();
    let bank = banks
        .create("audition")
        .map_err(|error| error.to_string())?;
    banks
        .load_clip(
            bank,
            "clip",
            StreamSource::Path(Arc::from(file)),
            AudioBankLoadOptions {
                codec,
                load_type: AudioClipLoadType::Streaming,
                max_frames: SCAN_FRAMES,
            },
        )
        .map_err(|error| error.to_string())?;
    banks
        .asset::<AudioClip>(bank, "clip")
        .map_err(|error| error.to_string())?
        .get()
        .map(|clip| AudioClip::clone(&clip))
        .ok_or_else(|| "The bound clip loaded but holds no sound.".to_owned())
}

/// One audition's engine and event, on whatever thread runs it.
pub(super) struct Audition {
    app: App,
    event: AudioEventId,
    clip: Option<AudioClip>,
    asked: bool,
    silent: Option<String>,
    /// Nothing else pulls the engine along without a device.
    manual: bool,
    rendered_at: Instant,
}

impl Audition {
    pub(super) fn start(
        definition: AudioEventDefinition,
        config: AudioConfig,
        clip: Option<&Path>,
        output: Output,
    ) -> Result<Self, String> {
        let mut app = App::new();
        app.add_plugin(AssetLoaderPlugin);
        app.add_resource(config);
        app.add_plugin(AudioPlugin::without_output());
        let clip = clip.map(|file| load_clip(&app, file)).transpose()?;
        // A request nothing can answer has nothing to play, so no device opens.
        let mut silent = None;
        if clip.is_some() && output == Output::Device {
            silent = switch_audio_output_mode(&mut app.world, AudioOutputMode::Realtime)
                .err()
                .map(|error| error.to_string());
        }
        let manual = clip.is_none() || output == Output::Manual || silent.is_some();
        let event = {
            let events = app.world.resource_mut::<AudioEvents>();
            let event = events
                .create(Arc::new(definition))
                .map_err(|error| error.to_string())?;
            events
                .start(event, Quantization::Immediate)
                .map_err(|error| error.to_string())?;
            event
        };
        Ok(Self {
            app,
            event,
            clip,
            asked: false,
            silent,
            manual,
            rendered_at: Instant::now(),
        })
    }

    /// Run the engine's frame, answer the request should it have come, and say
    /// where that leaves the audition.
    pub(super) fn pump(&mut self) -> AuditionState {
        if self.manual {
            let state = self.app.world.resource::<AudioState>();
            let rate = f64::from(state.clock_handle().sample_rate());
            let frames = (self.rendered_at.elapsed().as_secs_f64() * rate) as usize;
            self.rendered_at = Instant::now();
            if let Err(error) = state.render(frames) {
                return AuditionState::Failed(error.to_string());
            }
        }
        self.app.update();
        if !self.asked && self.heard_the_request() {
            self.asked = true;
            if let Some(clip) = &self.clip {
                let answered = self
                    .app
                    .world
                    .resource_mut::<AudioEvents>()
                    .set_programmer_clip(self.event, clip);
                if let Err(error) = answered {
                    return AuditionState::Failed(error.to_string());
                }
            }
        }
        self.state()
    }

    fn heard_the_request(&self) -> bool {
        self.app
            .world
            .read_events::<AudioNotice>()
            .is_some_and(|notices| {
                notices.iter().any(|notice| {
                    matches!(notice, AudioNotice::ProgrammerRequest { event, .. } if *event == self.event)
                })
            })
    }

    pub(super) fn state(&self) -> AuditionState {
        let events = self.app.world.resource::<AudioEvents>();
        let Some(instance) = events.instance(self.event) else {
            return AuditionState::Ended;
        };
        if let Some(error) = instance.error() {
            return AuditionState::Failed(error.to_owned());
        }
        if instance.state() == EventState::Stopped {
            return AuditionState::Ended;
        }
        match (self.asked, &self.clip, &self.silent) {
            (false, _, _) => AuditionState::Starting,
            (true, None, _) => AuditionState::Unanswered,
            (true, Some(_), None) => AuditionState::Playing,
            (true, Some(_), Some(reason)) => AuditionState::Silent(reason.clone()),
        }
    }

    /// Stop the event and let go of its instance.
    pub(super) fn stop(&mut self) -> Result<(), String> {
        let events = self.app.world.resource_mut::<AudioEvents>();
        events
            .stop(self.event, Fade::NONE)
            .map_err(|error| error.to_string())?;
        events
            .release(self.event)
            .map_err(|error| error.to_string())
    }

    /// The voices the engine holds, and whether the event's instance still lives.
    #[cfg(test)]
    pub(super) fn holds(&self) -> (usize, bool) {
        let state = self.app.world.resource::<AudioState>();
        let mixer = self.app.world.resource::<acacia_audio::AudioMixer>();
        let events = self.app.world.resource::<AudioEvents>();
        (
            acacia_audio::AudioInspection::capture(&state, &mixer, None, None)
                .voices
                .len(),
            events.instance(self.event).is_some(),
        )
    }
}

/// What a thread needs to run one audition.
pub(super) struct AuditionPlan {
    pub(super) definition: AudioEventDefinition,
    pub(super) config: AudioConfig,
    pub(super) clip: Option<PathBuf>,
    pub(super) output: Output,
}

/// The thread of one audition, from the panel's side. Dropping it ends the
/// audition and waits for the thread.
pub(super) struct AuditionWorker {
    stop: Option<Sender<()>>,
    reports: Receiver<AuditionState>,
    stopped: Receiver<()>,
}

impl AuditionWorker {
    /// Start the thread. Should `playing` come to hold, the audition ends: the
    /// game has the output.
    pub(super) fn spawn(plan: AuditionPlan, playing: Arc<AtomicBool>) -> Result<Self, String> {
        let (stop, stop_rx) = mpsc::channel();
        let (report_tx, reports) = mpsc::channel();
        let (stopped_tx, stopped) = mpsc::channel::<()>();
        thread::Builder::new()
            .name("acacia-audio-audition".to_owned())
            .spawn(move || {
                let _stopped = stopped_tx;
                run(plan, &stop_rx, &report_tx, &playing);
            })
            .map_err(|error| format!("Could not start the audition thread: {error}"))?;
        Ok(Self {
            stop: Some(stop),
            reports,
            stopped,
        })
    }

    /// The latest of what the thread has said since the last asking.
    pub(super) fn report(&self) -> Option<AuditionState> {
        self.reports.try_iter().last()
    }

    /// End the audition, and whether its thread is gone.
    pub(super) fn end(&mut self) -> bool {
        drop(self.stop.take());
        matches!(
            self.stopped.recv_timeout(STOP_WAIT),
            Err(RecvTimeoutError::Disconnected)
        )
    }
}

impl Drop for AuditionWorker {
    fn drop(&mut self) {
        self.end();
    }
}

fn run(
    plan: AuditionPlan,
    stop: &Receiver<()>,
    reports: &Sender<AuditionState>,
    playing: &AtomicBool,
) {
    let started = Audition::start(
        plan.definition,
        plan.config,
        plan.clip.as_deref(),
        plan.output,
    );
    let mut audition = match started {
        Ok(audition) => audition,
        Err(reason) => {
            let _ = reports.send(AuditionState::Failed(reason));
            return;
        }
    };
    let mut said = None;
    loop {
        let told = !matches!(stop.recv_timeout(TICK), Err(RecvTimeoutError::Timeout));
        let taken = playing.load(Ordering::Acquire);
        if told || taken {
            let stopped = audition.stop();
            let outcome = if taken {
                Err("The game is playing, and has the output.".to_owned())
            } else {
                stopped
            };
            if let Err(reason) = outcome {
                let _ = reports.send(AuditionState::Failed(reason));
            }
            return;
        }
        let state = audition.pump();
        if said.as_ref() != Some(&state) {
            let _ = reports.send(state.clone());
            said = Some(state.clone());
        }
        if state.is_over() {
            return;
        }
    }
}

/// The running audition of a panel, following Play for as long as it lasts.
pub(super) struct ProgrammerPreview {
    worker: AuditionWorker,
    subscription: u64,
}

impl ProgrammerPreview {
    /// Audition `definition`, answering its request with the clip `binding`
    /// names, or leaving it unanswered when that is empty.
    pub(super) fn start(definition: AudioEventDefinition, binding: &str) -> Result<Self, String> {
        let context = EditorContext::current()?;
        let root = context.project_root().ok_or("No project is open")?;
        let clip = match binding.trim() {
            "" => None,
            reference => {
                let asset = referenced_asset(reference)?.ok_or_else(|| {
                    format!("Reference '{reference}' names no asset in this project.")
                })?;
                Some(root.join(asset.path))
            }
        };
        let config = match std::fs::read(root.join(MIXER_SETTINGS_PATH)) {
            Ok(bytes) => {
                let table = acacia_app::decode_authored_settings_table(&bytes)?;
                <AudioConfig as acacia_app::SettingsProvider>::from_settings_table(&table)
                    .map_err(|error| error.to_string())?
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => AudioConfig::default(),
            Err(error) => return Err(error.to_string()),
        };

        let state = context.invoke(api::EDITOR_APPLICATION_PLAY_MODE_STATE, json!({}))?;
        if state.as_str() != Some("Edit") {
            return Err("The game is playing, and has the output.".to_owned());
        }
        let playing = Arc::new(AtomicBool::new(false));
        let follow = playing.clone();
        let subscription =
            context
                .events
                .subscribe(EditorEventKind::PlayModeChanged, move |event| {
                    follow.store(
                        event.data.get("state").and_then(|state| state.as_str()) != Some("Edit"),
                        Ordering::Release,
                    );
                })?;
        let plan = AuditionPlan {
            definition,
            config,
            clip,
            output: Output::Device,
        };
        match AuditionWorker::spawn(plan, playing) {
            Ok(worker) => Ok(Self {
                worker,
                subscription,
            }),
            Err(reason) => {
                context.events.unsubscribe(subscription);
                Err(reason)
            }
        }
    }

    pub(super) fn report(&self) -> Option<AuditionState> {
        self.worker.report()
    }
}

impl Drop for ProgrammerPreview {
    fn drop(&mut self) {
        if let Ok(context) = EditorContext::current() {
            context.events.unsubscribe(self.subscription);
        }
    }
}
