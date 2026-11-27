//! The recording view: a capture started and stopped from here and read back
//! from the file the game writes, looks taken at the game, and what any recording
//! opened is worth.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use serde_json::json;

use super::file::{LooksFile, ProfileLook, captures_dir, newest_capture, write_looks};
use super::replay::{OpenRun, Reading};
use super::show::{detail_text, verdict_text};
use crate::live::views::{LiveSource, mix_edit, status_line};
use acacia_audio_session_editor::live::{
    LiveCommandId, LiveCommandState, LiveObservation, LiveStatus,
};

/// The most looks a recording holds: two minutes at the usual rate.
pub const MAX_LOOKS: usize = 1200;
/// How long a game gets to write its log before the view says none has come.
pub const LOG_PATIENCE: Duration = Duration::from_secs(10);
/// The time between looks for the log, a read of one directory.
const LOOK_FOR_LOG_EVERY: Duration = Duration::from_millis(200);

/// Where a capture in the game stands, as far as this view has heard.
#[derive(Clone, Copy, Debug)]
enum Capture<Id> {
    Idle,
    Starting(Id),
    Recording {
        since: Instant,
    },
    Stopping(Id),
    /// Stopped: the game is writing its log.
    Closing {
        since: Instant,
        looked: Option<Instant>,
    },
}

/// Looks being taken.
#[derive(Debug)]
struct LooksRun {
    file: LooksFile,
    started: Instant,
    last: Option<(u64, u64)>,
}

impl LooksRun {
    fn new(started: Instant) -> Self {
        Self {
            file: LooksFile::default(),
            started,
            last: None,
        }
    }

    fn note(&mut self, seen: &LiveObservation) {
        match self.last {
            Some((runtime, sequence)) if runtime == seen.runtime => {
                if seen.sequence <= sequence {
                    return;
                }
                self.file.missed += seen.sequence - sequence - 1;
            }
            Some(_) => self.file.restarts += 1,
            None => {}
        }
        self.last = Some((seen.runtime, seen.sequence));
        let seconds = seen
            .received_at
            .saturating_duration_since(self.started)
            .as_secs_f64();
        self.file.looks.push(ProfileLook::of(seen, seconds));
        self.file.cut_short = self.file.looks.len() >= MAX_LOOKS;
    }
}

/// A recording opened: its name, and how it stands.
#[derive(Debug)]
struct Opened {
    name: String,
    run: Option<OpenRun>,
    reading: Reading,
}

/// What the document shows, one value per binding.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct RecordingText {
    pub status: String,
    pub verdict: String,
    pub detail: String,
}

/// The state of the recording window.
#[derive(Debug)]
pub struct RecordingView<Id = LiveCommandId> {
    pub file_field: String,
    capture: Capture<Id>,
    /// The newest log before this capture began: the next one is its own.
    before: Option<PathBuf>,
    looks: Option<LooksRun>,
    opened: Option<Opened>,
    problem: Option<String>,
    status: Option<LiveStatus>,
    seen: bool,
}

impl<Id> Default for RecordingView<Id> {
    fn default() -> Self {
        Self {
            file_field: String::new(),
            capture: Capture::Idle,
            before: None,
            looks: None,
            opened: None,
            problem: None,
            status: None,
            seen: false,
        }
    }
}

impl<Id: Copy> RecordingView<Id> {
    /// Ask the game to start capturing what it does.
    pub fn start_capture(
        &mut self,
        source: &mut impl LiveSource<CommandId = Id>,
        project: Option<&Path>,
    ) {
        self.problem = None;
        if !matches!(self.capture, Capture::Idle) {
            return;
        }
        let Some(project) = project else {
            self.problem =
                Some("A capture needs a project for the game to write it in.".to_owned());
            return;
        };
        if source.status().is_none() {
            self.problem = Some("There is no game to capture: enter Play first.".to_owned());
            return;
        }
        self.before = newest_capture(project);
        match mix_edit(json!({"operation": "start_capture"})).and_then(|edit| source.send(edit)) {
            Ok(command) => self.capture = Capture::Starting(command),
            Err(problem) => self.problem = Some(problem),
        }
    }

    /// Ask the game to stop capturing and write what it has.
    pub fn stop_capture(&mut self, source: &mut impl LiveSource<CommandId = Id>) {
        self.problem = None;
        if !matches!(self.capture, Capture::Recording { .. }) {
            self.problem = Some("Nothing is being captured.".to_owned());
            return;
        }
        match mix_edit(json!({"operation": "stop_capture"})).and_then(|edit| source.send(edit)) {
            Ok(command) => self.capture = Capture::Stopping(command),
            Err(problem) => self.problem = Some(problem),
        }
    }

    /// Start taking looks at the game. Whatever kind of game it is, near or far,
    /// this is what can be had of it from outside.
    pub fn start_looks(&mut self, now: Instant) {
        self.problem = None;
        if self.looks.is_none() {
            self.looks = Some(LooksRun::new(now));
        }
    }

    /// Stop taking looks, keep them with the project's recordings, and show them.
    pub fn stop_looks(&mut self, project: Option<&Path>) {
        self.problem = None;
        let Some(run) = self.looks.take() else {
            self.problem = Some("No looks are being taken.".to_owned());
            return;
        };
        let name = match project.map(|project| write_looks(project, &run.file)) {
            Some(Ok(path)) => file_name(&path),
            Some(Err(problem)) => {
                self.problem = Some(format!("These looks were not saved: {problem}"));
                "These looks".to_owned()
            }
            None => "These looks".to_owned(),
        };
        self.opened = Some(Opened {
            name,
            run: None,
            reading: Reading::Looks(run.file),
        });
    }

    /// Open the file the box names, among the project's recordings or by path.
    pub fn open_named(&mut self, project: Option<&Path>) {
        self.problem = None;
        let typed = self.file_field.trim();
        if typed.is_empty() {
            self.problem = Some("Name a recording to open.".to_owned());
            return;
        }
        let path = match project {
            Some(project) => captures_dir(project).join(typed),
            None => PathBuf::from(typed),
        };
        self.open(path);
    }

    /// Open the newest capture a game of this project wrote.
    pub fn open_newest(&mut self, project: Option<&Path>) {
        self.problem = None;
        match project.and_then(newest_capture) {
            Some(path) => self.open(path),
            None => self.problem = Some("This project holds no captures yet.".to_owned()),
        }
    }

    fn open(&mut self, path: PathBuf) {
        let name = file_name(&path);
        match OpenRun::start(path) {
            Ok(run) => {
                self.opened = Some(Opened {
                    name,
                    run: Some(run),
                    reading: Reading::Opening,
                });
            }
            Err(problem) => self.problem = Some(problem),
        }
    }

    /// Take in what has happened.
    pub fn update(
        &mut self,
        source: &impl LiveSource<CommandId = Id>,
        project: Option<&Path>,
        now: Instant,
    ) {
        self.status = source.status();
        let seen = source.observation();
        self.seen = self.status.is_some() && seen.is_some();
        if let (Some(run), Some(seen)) = (&mut self.looks, &seen) {
            run.note(seen);
        }
        let full = self.looks.as_ref().is_some_and(|run| run.file.cut_short);
        if full || (self.status.is_none() && self.looks.is_some()) {
            self.stop_looks(project);
        }
        self.follow_capture(source, project, now);
        if let Some(opened) = &mut self.opened
            && let Some(reading) = opened.run.as_ref().and_then(OpenRun::latest)
        {
            opened.reading = reading;
        }
    }

    fn follow_capture(
        &mut self,
        source: &impl LiveSource<CommandId = Id>,
        project: Option<&Path>,
        now: Instant,
    ) {
        let closing = Capture::Closing {
            since: now,
            looked: None,
        };
        match self.capture {
            Capture::Idle => {}
            // The game keeps the capture only as long as it runs, and writes it as
            // it stops, whatever became of the edits on their way.
            Capture::Starting(_) | Capture::Recording { .. } | Capture::Stopping(_)
                if self.status.is_none() =>
            {
                self.capture = closing;
            }
            Capture::Recording { .. } => {}
            Capture::Starting(command) => match source.command(command) {
                Some(LiveCommandState::Accepted { .. } | LiveCommandState::Observed { .. }) => {
                    self.capture = Capture::Recording { since: now };
                }
                Some(LiveCommandState::Pending) => {}
                other => self.give_up("start", other),
            },
            Capture::Stopping(command) => match source.command(command) {
                Some(LiveCommandState::Accepted { .. } | LiveCommandState::Observed { .. }) => {
                    self.capture = closing;
                }
                Some(LiveCommandState::Pending) => {}
                other => self.give_up("stop", other),
            },
            Capture::Closing { since, looked } => {
                if looked.is_some_and(|looked| {
                    now.saturating_duration_since(looked) < LOOK_FOR_LOG_EVERY
                }) {
                    return;
                }
                self.capture = Capture::Closing {
                    since,
                    looked: Some(now),
                };
                let newest = project.and_then(newest_capture);
                if newest != self.before
                    && let Some(newest) = newest
                {
                    self.capture = Capture::Idle;
                    self.open(newest);
                } else if now.saturating_duration_since(since) >= LOG_PATIENCE {
                    self.capture = Capture::Idle;
                    self.problem = Some(
                        "The capture ended, but no log has come. A game running elsewhere keeps its own files.".to_owned(),
                    );
                }
            }
        }
    }

    fn give_up(&mut self, what: &str, state: Option<LiveCommandState>) {
        self.capture = Capture::Idle;
        self.problem = Some(match state {
            Some(LiveCommandState::Rejected { message, .. }) => {
                format!("The game refused to {what} capturing: {message}")
            }
            Some(LiveCommandState::Lost { reason }) => {
                format!("The game did not hear the request to {what} capturing: {reason}")
            }
            _ => format!("The game did not hear the request to {what} capturing."),
        });
    }

    /// How the recording opened stands.
    pub fn reading(&self) -> Option<&Reading> {
        self.opened.as_ref().map(|opened| &opened.reading)
    }

    /// What to show now.
    pub fn text(&self, now: Instant) -> RecordingText {
        let mut status = status_line(self.status.as_ref(), self.seen);
        let capture = match self.capture {
            Capture::Idle => None,
            Capture::Starting(_) => Some("Starting a capture.".to_owned()),
            Capture::Recording { since } => Some(format!(
                "Capturing the game's commands for {:.1} s.",
                now.saturating_duration_since(since).as_secs_f32()
            )),
            Capture::Stopping(_) => Some("Stopping the capture.".to_owned()),
            Capture::Closing { .. } => Some("The game is writing its capture.".to_owned()),
        };
        if let Some(capture) = capture {
            status = format!("{status} {capture}");
        }
        if let Some(run) = &self.looks {
            status = format!(
                "{status} Taking looks: {} so far, of what the game reports.",
                run.file.looks.len()
            );
        }
        if let Some(problem) = &self.problem {
            status = format!("{status}\n{problem}");
        }
        let (verdict, detail) = self
            .opened
            .as_ref()
            .map_or_else(Default::default, |opened| {
                (
                    verdict_text(&opened.name, &opened.reading),
                    detail_text(&opened.reading),
                )
            });
        RecordingText {
            status,
            verdict,
            detail,
        }
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().map_or_else(
        || path.display().to_string(),
        |name| name.to_string_lossy().into_owned(),
    )
}
