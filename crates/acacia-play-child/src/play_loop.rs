//! The game's own loop: while Play runs, the child ticks the game at the
//! player's frame rate instead of once per host call.
//!
//! [`PlayLoop`] is the state the service loop keeps beside the backend. It
//! answers the requests that are about the loop itself -- the run mode and the
//! progress since the last poll, with the world the editor shows riding on
//! it -- and passes every other request to the backend. Whatever the game reports between two answers, the logs a tick
//! produced, the imports it failed to decode, the launch values it published
//! and the refusal of a one-way input above all, waits here until the next
//! answer that carries logs, so nothing the game says is lost and nothing is
//! said twice.

use std::time::{Duration, Instant};

use acacia_asset::RuntimeRole;
use acacia_editor_play::frame_handles::FrameHandleReceiver;
use acacia_editor_play::ipc::{Request, Response};
use acacia_editor_play::{
    PlayCursor, PlayError, PlayFailedLoad, PlayInput, PlayLaunchValue, PlayLog, PlayLogLevel, PlayModeBackend,
    PlayProgress, PlayRunMode, PlayTextInput, PlayWorldQuery,
};

use crate::protocol;

/// The rate a running game ticks at when its player settings name none.
const DEFAULT_FRAME_RATE: u32 = 60;

#[derive(Debug, Default)]
pub(crate) struct PlayLoop {
    /// The role this program plays.
    role: RuntimeRole,
    mode: PlayRunMode,
    frame: u64,
    logs: Vec<PlayLog>,
    failed_loads: Vec<PlayFailedLoad>,
    published_values: Vec<PlayLaunchValue>,
    runtime_error: Option<String>,
    /// The camera status the last poll reported, so a poll reports it only
    /// when it changed.
    camera_status: Option<String>,
    /// The cursor the last poll reported, so a poll reports it only when it
    /// changed. A session starts from the free cursor the editor assumes.
    cursor: PlayCursor,
    /// The text input the last poll reported, so a poll reports it only when
    /// it changed. A session starts taking no text, as the editor assumes.
    text_input: PlayTextInput,
    /// When the next tick is due, while the game runs.
    next_tick: Option<Instant>,
    /// The channel the editor hands slot memories over, when it gave one.
    frames: Option<FrameHandleReceiver>,
}

impl PlayLoop {
    pub(crate) fn new(role: RuntimeRole, frames: Option<FrameHandleReceiver>) -> Self {
        Self {
            role,
            frames,
            ..Self::default()
        }
    }

    /// Answer one request, against the loop or against `backend`.
    pub(crate) fn handle(&mut self, request: Request, backend: &mut dyn PlayModeBackend) -> Response {
        match request {
            Request::SetRunMode { mode } => {
                self.set_mode(mode);
                Response::Ack(Ok(()))
            }
            Request::Poll { world } => Response::Progress(Ok(self.progress(world, backend))),
            Request::Step { .. } if self.mode == PlayRunMode::Running => {
                Response::Step(Err(PlayError::backend("Step is valid only while Play is paused")))
            }
            request => {
                // A session starts paused, and an error and a published value
                // belong to the session they came from.
                if matches!(request, Request::Enter { .. } | Request::Exit) {
                    self.set_mode(PlayRunMode::Paused);
                    self.runtime_error = None;
                    self.published_values.clear();
                }
                // The editor starts a session from no camera, the free cursor
                // and no text input. A reload starts over from them only once
                // it succeeds; a refused reload leaves the live game as it is.
                if matches!(request, Request::Enter { .. } | Request::Exit) {
                    self.camera_status = None;
                    self.cursor = PlayCursor::default();
                    self.text_input = PlayTextInput::default();
                }
                // The editor freed the game's cursor itself, so it knows the
                // game's window holds the free one, in the shape it had, and
                // hears the game ask for another even when it is the one it
                // held before.
                if matches!(request, Request::Input(PlayInput::FreeCursor)) {
                    self.cursor = PlayCursor {
                        icon: self.cursor.icon,
                        ..PlayCursor::FREE
                    };
                }
                let mut response = protocol::handle(request, backend, self.role, self.frames.as_mut());
                if matches!(response, Response::ReloadScripts(Ok(_))) {
                    self.camera_status = None;
                    self.cursor = PlayCursor::default();
                    self.text_input = PlayTextInput::default();
                }
                if let Response::Step(Ok(result)) | Response::Entered { result: Ok(result), .. } = &mut response {
                    self.frame = result.frame;
                    result.logs.splice(0..0, self.logs.drain(..));
                    result.failed_loads.splice(0..0, self.failed_loads.drain(..));
                    result.published_values.splice(0..0, self.published_values.drain(..));
                }
                response
            }
        }
    }

    /// Act on a request the host wants no answer to. A refusal is kept as a
    /// warning for the next answer that carries logs.
    pub(crate) fn take(&mut self, request: Request, backend: &mut dyn PlayModeBackend) {
        if let Response::Ack(Err(error)) = self.handle(request, backend) {
            self.logs
                .push(PlayLog::new(PlayLogLevel::Warn, error.to_string(), "input"));
        }
    }

    /// Tick the game once if it runs and a frame is due, and say how long the
    /// loop may sleep before the next one. `None` means the game is not running
    /// and only a request can wake the loop.
    pub(crate) fn tick_if_due(&mut self, backend: &mut dyn PlayModeBackend) -> Option<Duration> {
        if self.mode != PlayRunMode::Running || !backend.is_active() {
            self.next_tick = None;
            return None;
        }
        let now = Instant::now();
        let due = *self.next_tick.get_or_insert(now);
        if now < due {
            return Some(due - now);
        }
        self.tick(backend);
        if self.mode != PlayRunMode::Running {
            self.next_tick = None;
            return None;
        }
        // A loop that fell behind does not race to catch up: it counts its
        // frames on from now.
        let next = (due + frame_interval(backend.target_frame_rate())).max(now);
        self.next_tick = Some(next);
        Some(next.saturating_duration_since(Instant::now()))
    }

    fn tick(&mut self, backend: &mut dyn PlayModeBackend) {
        match backend.step(1) {
            Ok(result) => {
                self.frame = result.frame;
                self.logs.extend(result.logs);
                self.failed_loads.extend(result.failed_loads);
                self.published_values.extend(result.published_values);
            }
            Err(error) => {
                self.set_mode(PlayRunMode::Paused);
                self.runtime_error = Some(error.to_string());
            }
        }
    }

    fn set_mode(&mut self, mode: PlayRunMode) {
        self.mode = mode;
        self.next_tick = None;
    }

    fn progress(&mut self, world: Option<PlayWorldQuery>, backend: &mut dyn PlayModeBackend) -> PlayProgress {
        let world = world.map(|query| backend.snapshot_since(query));
        let camera_status = backend.camera_status();
        let camera_status = if camera_status == self.camera_status {
            None
        } else {
            self.camera_status.clone_from(&camera_status);
            camera_status
        };
        let cursor = backend.cursor();
        let cursor = (cursor != self.cursor).then(|| {
            self.cursor = cursor;
            cursor
        });
        let text_input = backend.text_input();
        let text_input = (text_input != self.text_input).then(|| {
            self.text_input = text_input;
            text_input
        });
        PlayProgress {
            frame: self.frame,
            logs: std::mem::take(&mut self.logs),
            runtime_error: self.runtime_error.take(),
            world,
            camera_status,
            cursor,
            text_input,
            failed_loads: std::mem::take(&mut self.failed_loads),
            published_values: std::mem::take(&mut self.published_values),
        }
    }
}

fn frame_interval(target_frame_rate: Option<u32>) -> Duration {
    let rate = target_frame_rate.filter(|rate| *rate > 0).unwrap_or(DEFAULT_FRAME_RATE);
    Duration::from_secs_f64(1.0 / f64::from(rate))
}
