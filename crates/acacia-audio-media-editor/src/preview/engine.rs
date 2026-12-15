//! The thread that owns the preview engine. Opening a device or a file takes
//! as long as the device or the disk likes, so nothing here runs on the frame
//! tick: the provider passes messages, and this thread does the waiting.
//!
//! Opening an asset finds its clip and describes it. Only `Audition::Play`
//! starts a voice, and an engine with it.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Weak};
use std::thread;
use std::time::Duration;

use acacia_audio::{AudioEventDefinition, Instrument};

use super::NO_CLIP;
use super::audition::{Audition, AuditionStatus, Engine, Selected, Started, Transport};
use super::counters::SharedCounters;
use acacia_audio_session_editor::document::parse_document;
use acacia_audio_session_editor::output::PreviewOutput;

/// How often a playing engine is looked after.
const TICK: Duration = Duration::from_millis(20);
/// How long stopping waits for a device that will not close before the thread
/// is left to finish alone.
const STOP_WAIT: Duration = Duration::from_secs(2);

/// What Play gets while the game has the output.
const WAITING_FOR_GAME: &str = "Previews wait while the game plays.";
/// What Play gets while an event is still resolving its clip reference.
const LOADING_CLIP: &str = "Opening the clip to audition; play again once it loads.";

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
    /// Something the Clip Audition window asks of the open clip.
    Audition(Audition),
    Release(u64),
    #[cfg(test)]
    Panic,
    #[cfg(test)]
    Barrier(Sender<()>),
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
    commands: Option<Arc<Sender<Command>>>,
    reports: Receiver<Report>,
    stopped: Receiver<()>,
}

impl PreviewWorker {
    /// Start the thread. While `playing` holds, it plays nothing: the game has
    /// the output.
    pub(super) fn spawn(counters: Arc<SharedCounters>, playing: Arc<AtomicBool>) -> Result<Self, String> {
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
                Auditions::new(report_tx, counters, playing).run(command_rx);
            })
            .map_err(|error| format!("Could not start the audio preview thread: {error}"))?;
        Ok(Self {
            commands: Some(Arc::new(commands)),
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

    /// A way to reach the thread that does not keep it running.
    pub(super) fn commander(&self) -> Weak<Sender<Command>> {
        self.commands.as_ref().map_or_else(Weak::new, Arc::downgrade)
    }

    #[cfg(test)]
    pub(super) fn wait_report(&self, patience: Duration) -> Report {
        self.reports.recv_timeout(patience).expect("The preview never answered")
    }

    #[cfg(test)]
    pub(super) fn wait_stopped(&self, patience: Duration) {
        assert!(
            matches!(
                self.stopped.recv_timeout(patience),
                Err(mpsc::RecvTimeoutError::Disconnected)
            ),
            "The preview thread never stopped"
        );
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
        self.counters.publish(None, AuditionStatus::default());
        self.counters.workers.fetch_sub(1, Ordering::AcqRel);
        #[cfg(test)]
        self.counters.notify_changed();
    }
}

/// An event waiting to hear where its clip is.
struct Waiting {
    request: u64,
    project: PathBuf,
    note: String,
    output: PreviewOutput,
}

/// A clip about to open, and how the panel should name it.
struct Clip<'a> {
    file: &'a Path,
    path: &'a str,
    note: String,
}

pub(super) struct Auditions {
    reports: Sender<Report>,
    counters: Arc<SharedCounters>,
    playing: Arc<AtomicBool>,
    pub(super) engine: Option<Engine>,
    waiting: Option<Waiting>,
    selected: Option<Selected>,
    /// Why a failed open left nothing selected; shown if auditioned next.
    unopened_reason: Option<(u64, String)>,
    /// Why an audition action did nothing when no clip is selected.
    message: String,
}

impl Auditions {
    pub(super) fn new(reports: Sender<Report>, counters: Arc<SharedCounters>, playing: Arc<AtomicBool>) -> Self {
        Self {
            reports,
            counters,
            playing,
            engine: None,
            waiting: None,
            selected: None,
            unopened_reason: None,
            message: String::new(),
        }
    }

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
                self.retire_if_stopped();
                self.handle(command);
            }
            self.look_after();
            self.publish();
        }
    }

    pub(super) fn handle(&mut self, command: Command) {
        match command {
            Command::Open(open) => self.open(open),
            Command::Resolved { request, path } => {
                let Some(waiting) = self.waiting.take_if(|waiting| waiting.request == request) else {
                    return;
                };
                match path {
                    Ok(path) => {
                        let file = waiting.project.join(&path);
                        let clip = Clip {
                            file: &file,
                            path: &path,
                            note: format!("{}{}", path, waiting.note),
                        };
                        self.select(request, clip, waiting.output);
                    }
                    Err(error) => self.fail(request, error),
                }
            }
            Command::Audition(action) => self.audition(action),
            Command::Release(request) => {
                self.waiting.take_if(|waiting| waiting.request == request);
                self.engine.take_if(|engine| engine.request == request);
                self.unopened_reason.take_if(|(failed, _)| *failed == request);
                if self
                    .selected
                    .take_if(|selected| selected.clip.request == request)
                    .is_some()
                {
                    self.message.clear();
                }
            }
            #[cfg(test)]
            Command::Panic => panic!("the test asked for this"),
            #[cfg(test)]
            Command::Barrier(done) => {
                self.publish();
                done.send(()).unwrap();
            }
        }
    }

    fn open(&mut self, open: Open) {
        self.engine = None;
        self.waiting = None;
        self.selected = None;
        self.unopened_reason = None;
        self.message.clear();
        let file = open.project.join(&open.path);
        match open.subject {
            Subject::Clip => {
                let clip = Clip {
                    file: &file,
                    path: &open.path,
                    note: String::new(),
                };
                self.select(open.request, clip, open.output);
            }
            Subject::Event => self.open_event(open, &file),
        }
    }

    fn open_event(&mut self, open: Open, file: &Path) {
        let definition = std::fs::read_to_string(file)
            .map_err(|error| format!("{}: {error}", open.path))
            .and_then(|text| {
                parse_document::<AudioEventDefinition>(&text).map_err(|error| format!("{}: {error}", open.path))
            });
        let definition = match definition {
            Ok(definition) => definition,
            Err(error) => return self.fail(open.request, error),
        };
        let (reference, note) = match audition_clip(&definition.instrument) {
            Ok(audition) => audition,
            Err(reason) => {
                self.unopened_reason = Some((open.request, reason.to_owned()));
                return self.ready(open.request, definition.name, reason.to_owned());
            }
        };
        match clip_reference(reference) {
            ClipReference::Project(path) => {
                let file = open.project.join(path);
                let clip = Clip {
                    file: &file,
                    path,
                    note: format!("{path}{note}"),
                };
                self.select(open.request, clip, open.output);
            }
            ClipReference::Asset(id) => {
                self.waiting = Some(Waiting {
                    request: open.request,
                    project: open.project,
                    note,
                    output: open.output,
                });
                self.publish();
                let _ = self.reports.send(Report::Resolve {
                    request: open.request,
                    reference: id.to_owned(),
                });
            }
            ClipReference::Elsewhere => {
                let reason = format!("'{reference}' is not in this project, so it cannot be auditioned here.");
                self.unopened_reason = Some((open.request, reason.clone()));
                self.ready(open.request, definition.name, reason);
            }
        }
    }

    /// Open the clip for the Clip Audition window, and tell the panel what it is.
    fn select(&mut self, request: u64, clip: Clip<'_>, output: PreviewOutput) {
        if self.playing.load(Ordering::Acquire) {
            let reason = format!("{WAITING_FOR_GAME} Select this asset again after Stop.");
            self.unopened_reason = Some((request, reason.clone()));
            self.ready(request, String::new(), reason);
            return;
        }
        match Engine::describe(request, clip.file, clip.path, output) {
            Ok(described) => {
                let selected = Selected::new(described, output);
                let detail = selected.detail();
                self.unopened_reason = None;
                self.message.clear();
                self.selected = Some(selected);
                let message = if clip.note.is_empty() {
                    "Play it from the Clip Audition window.".to_owned()
                } else {
                    format!("{}: play it from the Clip Audition window.", clip.note)
                };
                self.ready(request, detail, message);
            }
            Err(error) => self.fail(request, format!("{}: {error}", clip.file.display())),
        }
    }

    fn audition(&mut self, action: Audition) {
        let Some(selected) = self.selected.as_mut() else {
            if matches!(action, Audition::Stop) {
                self.message.clear();
            } else if self.waiting.is_some() {
                self.message = LOADING_CLIP.to_owned();
            } else if let Some((_, reason)) = &self.unopened_reason {
                self.message = reason.clone();
            } else {
                self.message = NO_CLIP.to_owned();
            }
            return;
        };
        selected.message.clear();
        let outcome = match action {
            Audition::Play => {
                self.play();
                return;
            }
            Audition::Stop => {
                self.engine = None;
                selected.settings.start = 0.0;
                return;
            }
            change => selected.change(change, self.engine.as_mut()),
        };
        if let Err(error) = outcome {
            selected.message = error;
        }
    }

    fn play(&mut self) {
        self.retire_if_stopped();
        let Some(selected) = self.selected.as_mut() else {
            return;
        };
        if let Some(engine) = self.engine.as_mut() {
            if let Err(error) = engine.resume() {
                selected.message = error;
            }
            return;
        }
        if self.playing.load(Ordering::Acquire) {
            selected.message = WAITING_FOR_GAME.to_owned();
            return;
        }
        match Engine::start(selected) {
            Ok(Started::Playing(engine)) => {
                self.engine = Some(*engine);
                // After the engine shows, so that whoever counts this audition
                // does not take the moment before it for the moment after.
                self.publish();
                self.counters.auditions.fetch_add(1, Ordering::AcqRel);
            }
            Ok(Started::Silent { reason }) => selected.message = format!("No sound: {reason}"),
            Err(error) => selected.message = error,
        }
    }

    fn retire_if_stopped(&mut self) {
        if self
            .engine
            .as_ref()
            .is_some_and(|engine| engine.transport() == Transport::Stopped)
        {
            self.retire_stopped_engine();
        }
    }

    fn retire_stopped_engine(&mut self) {
        self.engine = None;
        if let Some(selected) = self.selected.as_mut() {
            selected.settings.start = 0.0;
        }
    }

    /// Give up the output while the game plays, and the engine once its voice
    /// has played out, which puts the clip back at its start.
    pub(super) fn look_after(&mut self) {
        if self.playing.load(Ordering::Acquire) {
            self.engine = None;
            return;
        }
        if self.engine.as_mut().is_some_and(|engine| !engine.pump()) {
            self.retire_stopped_engine();
        }
    }

    fn publish(&self) {
        self.counters.publish(self.engine.as_ref(), self.status());
    }

    pub(super) fn status(&self) -> AuditionStatus {
        let Some(selected) = &self.selected else {
            return AuditionStatus {
                message: self.message.clone(),
                ..AuditionStatus::default()
            };
        };
        let (transport, position) = match &self.engine {
            Some(engine) => (engine.transport(), engine.position()),
            None => (Transport::Stopped, f64::from(selected.settings.start)),
        };
        AuditionStatus {
            clip: Some(selected.clip.clone()),
            transport,
            position,
            settings: selected.settings.clone(),
            message: selected.message.clone(),
        }
    }

    fn ready(&self, request: u64, detail: String, message: String) {
        // Publish before sending the report so readers see the updated status.
        self.publish();
        let _ = self.reports.send(Report::Ready {
            request,
            detail,
            message,
        });
    }

    fn fail(&mut self, request: u64, error: String) {
        self.unopened_reason = Some((request, error.clone()));
        self.publish();
        let _ = self.reports.send(Report::Failed { request, error });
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
        [clip] => Ok((clip, String::new())),
        [clip, rest @ ..] => Ok((clip, format!(", the first of {} clips", rest.len() + 1))),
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
