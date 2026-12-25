//! An out-of-process [`PlayModeBackend`]: a proxy that forwards every trait call
//! to a child process over the line-framed [`ipc`](crate::ipc) protocol.
//!
//! The proxy adds no policy of its own. One call is one request frame out and
//! one answer frame back, in order, over one pair of pipes, so a backend reached
//! through this type is the backend the child owns -- including its refusals,
//! which travel as ordinary [`PlayError`] values rather than being reinterpreted
//! here. Input alone goes out one-way, behind the frames queued before it, so a
//! busy game never holds up the editor that feeds it.
//!
//! What the proxy does own is the child's fate. A play child runs an engine, and
//! an engine can crash: every transport failure therefore ends in the child's
//! exit status instead of in a stalled read, and the failure is remembered so
//! the calls that follow report it rather than writing into a dead pipe.
//! Dropping the backend retires the child -- by shutdown request while it still
//! listens, by signal when it does not -- so no play child outlives its host.
//!
//! A child that answers nothing at all is the same problem without an event to
//! notice, so every call carries a deadline: past it the child is killed and
//! reaped by the call it left waiting, which is what keeps a wedged engine from
//! taking the editor's UI thread down with it.

use std::cell::{Cell, RefCell};
use std::ffi::OsString;
#[cfg(all(test, unix))]
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus};
use std::sync::{Arc, atomic::AtomicBool};
use std::time::{Duration, Instant};

use acacia_inspection::{
    InspectionReply, InspectionRequest, InspectionTransport, InspectionUnavailable, PlaySessionId,
};
use acacia_node::{NodeData, NodeFile};
use acacia_process_supervisor::LineChannel;

use crate::frame_handles::FrameHandleSender;
use crate::ipc::{Request, Response};
use crate::{
    LiveNodeEdit, NavBakeParams, NavBakeReport, PlayError, PlayInput, PlayInputState, PlayLog, PlayModeBackend,
    PlayProgress, PlayRunMode, PlaySessionStart, PlayStepResult, PlayUICanvasSnapshot, PlayViewport, PlayWorldDiff,
    PlayWorldQuery, PresentTarget, RenderedFrame, ScriptReloadResult, SharedFrameSlots,
};

use channel::Channel;
use child_stderr::ChildStderr;

mod channel;
mod child_stderr;
#[cfg(all(unix, any(test, feature = "benchmarks")))]
#[doc(hidden)]
pub mod workloads;

/// Environment variable naming the compiled play child.
///
/// A host cannot derive the child's path from its own: the child is a separate
/// binary built by a separate command. Whoever builds one names it here, as an
/// absolute path, the way the editor's import fixture worker is named by its own
/// variable.
pub const CHILD_PATH_VAR: &str = "ACACIA_PLAY_CHILD_PATH";

/// How long a call waits for the child's answer before the child is retired.
///
/// Every trait call is made on the thread that drives the editor's UI, so an
/// answer that never comes may not be waited for without a bound: past this one
/// the child is killed, the failure is kept, and the call reports it. The value
/// is generous rather than snappy because a legitimate answer can be a whole
/// engine entering play, and a deadline that fires on a working session would be
/// worse than the hang it guards against.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(10);

/// A [`PlayModeBackend`] that forwards each call to a play child process.
///
/// Construct one with [`spawn`](Self::spawn) or [`from_env`](Self::from_env).
/// The proxy holds one outstanding call at a time -- the trait is synchronous --
/// so request ids simply count up and each answer must echo the id it belongs
/// to.
#[derive(Debug)]
pub struct IpcPlayBackend {
    /// The trait hands out `&self` for the observing methods, which still have
    /// to write a request, so the pipes live behind a cell. Nothing reenters a
    /// call, so the borrow is never contended.
    channel: RefCell<Channel>,
    /// The session the child reported since it last entered Play. The child
    /// keeps one from entering to leaving, so it is asked for once.
    session: Cell<Option<PlaySessionId>>,
    /// The channel the child takes frame slot memory over, when this platform
    /// has one and the child was spawned with it.
    frames: Option<FrameHandleSender>,
    stderr: ChildStderr,
    timeout: Duration,
}

impl IpcPlayBackend {
    /// Spawn `child` and speak the protocol to it over its standard streams.
    ///
    /// Its standard error is read on a thread of its own. Every line goes on to
    /// this process's standard error, and [`take_stderr_logs`] answers with it.
    ///
    /// [`take_stderr_logs`]: PlayModeBackend::take_stderr_logs
    pub fn spawn(child: &Path) -> Result<Self, PlayError> {
        Self::spawn_with_timeout(child, REQUEST_TIMEOUT)
    }

    /// Spawn `child` and give every call `timeout` to be answered.
    ///
    /// The deadline is a constructor argument rather than a setter because it
    /// bounds the very first call: a child that never answers must be caught by
    /// the call that found that out, not by whoever remembered to configure the
    /// proxy afterwards.
    pub fn spawn_with_timeout(child: &Path, timeout: Duration) -> Result<Self, PlayError> {
        Self::spawn_command(&mut Command::new(child), timeout)
    }

    pub(crate) fn spawn_command(command: &mut Command, timeout: Duration) -> Result<Self, PlayError> {
        acacia_paths::pipeline_cache::share_directory(command);
        // Without the channel, Play shows its frames through the ring's CPU
        // copy.
        let mut frames = match FrameHandleSender::for_child(command) {
            Ok(frames) => Some(frames),
            Err(error) => {
                if error.kind() != std::io::ErrorKind::Unsupported {
                    tracing::warn!("the play child gets no frame handle channel: {error}");
                }
                None
            }
        };
        let transport = LineChannel::spawn_reading_stderr(command, timeout)
            .map_err(|error| PlayError::backend(error.to_string()))?;
        let channel = Channel::new(transport);
        if let (Some(frames), Some(pid)) = (frames.as_mut(), channel.child_id()) {
            frames.spawned(pid);
        }
        Ok(Self {
            channel: RefCell::new(channel),
            session: Cell::new(None),
            frames,
            stderr: ChildStderr::default(),
            timeout,
        })
    }

    /// Spawn the child named by [`CHILD_PATH_VAR`].
    pub fn from_env() -> Result<Self, PlayError> {
        Self::from_env_with_timeout(REQUEST_TIMEOUT)
    }

    pub(crate) fn from_env_with_timeout(timeout: Duration) -> Result<Self, PlayError> {
        let child = configured_child(std::env::var_os(CHILD_PATH_VAR))?;
        Self::spawn_with_timeout(&child, timeout)
    }

    /// Speak the protocol over an already-open transport.
    ///
    /// `answers` carries the child's frames in, `requests` carries this host's
    /// frames out. Tests pass a socket pair to pin forwarding rules without
    /// starting an engine. `timeout` bounds the wait for each answer.
    #[cfg(all(test, unix))]
    pub(crate) fn over_transport(
        answers: impl Read + Send + 'static,
        requests: impl Write + Send + 'static,
        timeout: Duration,
    ) -> Self {
        Self {
            channel: RefCell::new(Channel::new(LineChannel::over_transport(answers, requests, timeout))),
            session: Cell::new(None),
            frames: None,
            stderr: ChildStderr::default(),
            timeout,
        }
    }

    /// The process id of the play child, for a proxy that spawned one.
    ///
    /// A host that has to answer for the processes it started -- a test above
    /// all -- needs a name for the one behind this proxy that outlives the
    /// proxy itself, because what it asks about the child is whether anything
    /// is left of it.
    pub fn child_id(&self) -> Option<u32> {
        self.channel.borrow().child_id()
    }

    /// Whether the child can still be asked something. One that is lost
    /// answers every call with how it was lost.
    pub(crate) fn takes_requests(&self) -> bool {
        self.channel.borrow().takes_requests()
    }

    /// Retire the child and report the status it exited with.
    ///
    /// Dropping the backend does exactly this and discards the status; a caller
    /// that wants to see the child's fate -- a test asserting nothing was left
    /// running, above all -- shuts it down by hand instead.
    pub fn shutdown(mut self) -> Result<Option<ExitStatus>, PlayError> {
        self.channel.get_mut().close()
    }

    /// Retire the child as dropping the backend does, and answer with the last
    /// lines it wrote.
    pub(crate) fn retire(&mut self) -> Vec<PlayLog> {
        if let Err(error) = self.channel.get_mut().close() {
            tracing::warn!("play child cleanup failed: {error}");
        }
        self.take_stderr_logs()
    }

    pub fn set_cancellation(&mut self, canceled: Arc<AtomicBool>) {
        self.channel.get_mut().set_cancellation(canceled);
    }

    pub fn set_deadline(&mut self, deadline: Instant) {
        self.channel.get_mut().set_deadline(deadline);
    }

    pub fn abort(&mut self) -> Result<(), PlayError> {
        self.channel.get_mut().abort()
    }

    /// Forward one request and return the answer that echoed its id.
    fn call(&self, request: Request) -> Result<Response, PlayError> {
        self.channel.borrow_mut().call(request)
    }

    /// Forward a request whose method reports only success or failure.
    fn ack(&self, request: Request) -> Result<(), PlayError> {
        match self.call(request)? {
            Response::Ack(result) => result,
            other => Err(mismatch("Ack", &other)),
        }
    }

    /// Forward a request to the inspection provider of `domain`.
    ///
    /// A child that exits or passes its deadline with the request open takes
    /// the session with it, and that is the request's answer. A child that has
    /// no answer to give goes on with its session.
    fn inspection(&self, domain: String, request: Request) -> InspectionReply {
        let failure = match self.call(request) {
            Ok(Response::Inspection(reply)) => return reply,
            Ok(other) => mismatch("Inspection", &other),
            Err(error) if self.takes_requests() => {
                return Err(InspectionUnavailable::ProviderFailed {
                    domain,
                    detail: error.to_string(),
                });
            }
            Err(error) => error,
        };
        Err(InspectionUnavailable::SessionEnded {
            detail: failure.to_string(),
        })
    }

    /// Forward one of the trait's infallible predicates.
    ///
    /// The trait leaves these no way to report a failure, so a predicate that
    /// cannot be answered reads `false` and records why: the next fallible call
    /// is the one that tells the host what happened.
    fn flag(&self, request: Request) -> bool {
        let failure = match self.call(request) {
            Ok(Response::Flag(flag)) => return flag,
            Ok(other) => mismatch("Flag", &other),
            Err(error) => error,
        };
        self.channel.borrow_mut().remember(failure.to_string());
        false
    }
}

impl Drop for IpcPlayBackend {
    fn drop(&mut self) {
        self.retire();
    }
}

impl PlayModeBackend for IpcPlayBackend {
    fn set_viewport(&mut self, viewport: PlayViewport) -> Result<(), PlayError> {
        self.ack(Request::SetViewport { viewport })
    }

    fn enter(&mut self, start: PlaySessionStart<'_>) -> Result<PlayStepResult, PlayError> {
        self.session.set(None);
        let answer = self.call(Request::Enter {
            world: start.world.clone(),
            project_root: start.project_root.to_path_buf(),
            launch_values: start.launch_values.to_vec(),
            unloaded_components: start.unloaded_components.to_vec(),
        })?;
        let result = match answer {
            Response::Entered { role, .. } if role != start.role => {
                return Err(PlayError::WrongRole {
                    game: start.role,
                    program: role,
                });
            }
            Response::Entered { result, .. } => result?,
            other => return Err(mismatch("Enter", &other)),
        };
        self.stderr.answered(&result.logs);
        Ok(result)
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        let result = match self.call(Request::Step { frames })? {
            Response::Step(result) => result?,
            other => return Err(mismatch("Step", &other)),
        };
        self.stderr.answered(&result.logs);
        Ok(result)
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.session.set(None);
        self.ack(Request::Exit)
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        match self.call(Request::Snapshot)? {
            Response::Snapshot(result) => result,
            other => Err(mismatch("Snapshot", &other)),
        }
    }

    fn ui_canvas_snapshots(&self) -> Result<Vec<PlayUICanvasSnapshot>, PlayError> {
        match self.call(Request::UICanvasSnapshots)? {
            Response::UICanvasSnapshots(result) => result,
            other => Err(mismatch("UICanvasSnapshots", &other)),
        }
    }

    fn snapshot_since(&mut self, query: PlayWorldQuery) -> Result<PlayWorldDiff, PlayError> {
        match self.call(Request::SnapshotSince { query })? {
            Response::WorldDiff(result) => result,
            other => Err(mismatch("WorldDiff", &other)),
        }
    }

    /// The child's camera, `None` when it cannot be reached -- see
    /// [`is_active`](Self::is_active).
    fn camera_status(&self) -> Option<String> {
        let failure = match self.call(Request::CameraStatus) {
            Ok(Response::CameraStatus(status)) => return status,
            Ok(other) => mismatch("CameraStatus", &other),
            Err(error) => error,
        };
        self.channel.borrow_mut().remember(failure.to_string());
        None
    }

    fn input_state_since(&mut self, query: crate::PlayInputQuery) -> Result<crate::PlayInputDiff, PlayError> {
        match self.call(Request::InputStateSince { query })? {
            Response::InputDiff(result) => result,
            other => Err(mismatch("InputDiff", &other)),
        }
    }

    fn input_state(&self) -> Result<PlayInputState, PlayError> {
        match self.call(Request::InputState)? {
            Response::InputState(result) => result,
            other => Err(mismatch("InputState", &other)),
        }
    }

    fn send_command(&mut self, script: &str, field: &str, value: &str) -> Result<(), PlayError> {
        self.ack(Request::SendCommand {
            script: script.to_owned(),
            field: field.to_owned(),
            value: value.to_owned(),
        })
    }

    /// Queue an input for the child and return without waiting on it.
    ///
    /// A refusal cannot come back here; the child reports it in the logs of the
    /// next call that answers with logs.
    fn send_input(&mut self, input: PlayInput) -> Result<(), PlayError> {
        self.channel.get_mut().send_oneway(Request::Input(input))
    }

    fn render_frame(
        &mut self,
        world: &NodeFile,
        project_root: &Path,
        width: u32,
        height: u32,
        output: &Path,
    ) -> Result<RenderedFrame, PlayError> {
        let request = Request::RenderFrame {
            world: world.clone(),
            project_root: project_root.to_path_buf(),
            width,
            height,
            output: output.to_path_buf(),
        };
        match self.call(request)? {
            Response::RenderFrame(result) => result,
            other => Err(mismatch("RenderFrame", &other)),
        }
    }

    fn bake_nav_mesh(
        &mut self,
        vertices: &[f32],
        indices: &[u32],
        params: &NavBakeParams,
    ) -> Result<NavBakeReport, PlayError> {
        let request = Request::BakeNavMesh {
            vertices: vertices.to_vec(),
            indices: indices.to_vec(),
            params: params.clone(),
        };
        match self.call(request)? {
            Response::BakeNavMesh(result) => result,
            other => Err(mismatch("BakeNavMesh", &other)),
        }
    }

    fn apply_node(&mut self, node: &NodeData, edit: &LiveNodeEdit) -> Result<(), PlayError> {
        self.ack(Request::ApplyNode {
            node: node.clone(),
            edit: edit.clone(),
        })
    }

    fn delete_nodes(&mut self, ids: &[uuid::Uuid]) -> Result<(), PlayError> {
        self.ack(Request::DeleteNodes { ids: ids.to_vec() })
    }

    fn duplicate_nodes(&mut self, ids: &[uuid::Uuid]) -> Result<Vec<uuid::Uuid>, PlayError> {
        match self.call(Request::DuplicateNodes { ids: ids.to_vec() })? {
            Response::NodeIds(result) => result,
            other => Err(mismatch("NodeIds", &other)),
        }
    }

    fn reload_scripts(&mut self, project_root: &Path) -> Result<ScriptReloadResult, PlayError> {
        let request = Request::ReloadScripts {
            project_root: project_root.to_path_buf(),
        };
        match self.call(request)? {
            Response::ReloadScripts(result) => result,
            other => Err(mismatch("ReloadScripts", &other)),
        }
    }

    fn refresh_imports(&mut self) -> Result<(), PlayError> {
        self.ack(Request::RefreshImports)
    }

    fn set_present(&mut self, present: PresentTarget) -> Result<(), PlayError> {
        self.ack(Request::SetPresent { present })
    }

    /// The memories go over the frame handle channel, and the request that
    /// follows them tells the child to take them.
    fn share_frame_slots(&mut self, slots: SharedFrameSlots) -> Result<(), PlayError> {
        let Some(frames) = self.frames.as_mut() else {
            return Err(PlayError::FramesNotShared(
                "the play child has no frame handle channel".to_string(),
            ));
        };
        frames.send(&slots, self.timeout).map_err(|error| {
            PlayError::FramesNotShared(format!("the frame slots did not reach the play child: {error}"))
        })?;
        self.ack(Request::ShareFrameSlots {
            descriptor: slots.descriptor,
        })
    }

    fn set_run_mode(&mut self, mode: PlayRunMode) -> Result<(), PlayError> {
        self.ack(Request::SetRunMode { mode })
    }

    fn poll(&mut self, world: Option<PlayWorldQuery>) -> Result<PlayProgress, PlayError> {
        let progress = match self.call(Request::Poll { world })? {
            Response::Progress(result) => result?,
            other => return Err(mismatch("Progress", &other)),
        };
        self.stderr.answered(&progress.logs);
        Ok(progress)
    }

    fn take_stderr_logs(&mut self) -> Vec<PlayLog> {
        let (lines, ended) = self.channel.get_mut().take_stderr_lines();
        self.stderr.read(lines, ended)
    }

    /// The child's frame rate, `None` when it cannot be reached -- see
    /// [`is_active`](Self::is_active).
    fn target_frame_rate(&self) -> Option<u32> {
        let failure = match self.call(Request::TargetFrameRate) {
            Ok(Response::FrameRate(rate)) => return rate,
            Ok(other) => mismatch("FrameRate", &other),
            Err(error) => error,
        };
        self.channel.borrow_mut().remember(failure.to_string());
        None
    }

    fn inspection_session(&self) -> Option<PlaySessionId> {
        InspectionTransport::session(self)
    }

    fn inspect(&mut self, request: InspectionRequest) -> InspectionReply {
        InspectionTransport::capture(self, request)
    }

    fn inspection_command(&mut self, request: InspectionRequest) -> InspectionReply {
        InspectionTransport::command(self, request)
    }

    /// Whether the child reports an active session.
    ///
    /// A child that cannot be reached reads as inactive, because the trait
    /// leaves no way to say otherwise here; the failure is kept and reported by
    /// the next call that can carry it.
    fn is_active(&self) -> bool {
        self.flag(Request::IsActive)
    }

    /// Whether the child reports loaded scripts, `false` when it cannot be
    /// reached -- see [`is_active`](Self::is_active).
    fn scripts_loaded(&self) -> bool {
        self.flag(Request::ScriptsLoaded)
    }
}

/// Validate what [`CHILD_PATH_VAR`] holds.
///
/// Separate from [`IpcPlayBackend::from_env`] so both refusals can be pinned
/// without a test rewriting the environment out from under its neighbours.
pub(crate) fn configured_child(value: Option<OsString>) -> Result<PathBuf, PlayError> {
    let Some(value) = value else {
        return Err(PlayError::backend(format!(
            "{CHILD_PATH_VAR} is not set; it must name the compiled acacia-play-child binary"
        )));
    };
    let child = PathBuf::from(value);
    if !child.is_absolute() {
        return Err(PlayError::backend(format!(
            "{CHILD_PATH_VAR} must be an absolute path, got {}",
            child.display()
        )));
    }
    Ok(child)
}

/// The error for an answer that is not the one this method asked for.
///
/// The answer's shape, not its payload, is what is reported: a `Snapshot` answer
/// to a `Step` call names both, and a world that happened to ride along in it is
/// of no interest to the host.
fn mismatch(expected: &str, response: &Response) -> PlayError {
    PlayError::backend(format!(
        "the play child answered a {expected} call with {}",
        variant_name(response)
    ))
}

/// The name of a response variant, for a failure message.
fn variant_name(response: &Response) -> &'static str {
    match response {
        Response::Ack(_) => "Ack",
        Response::Entered { .. } => "Entered",
        Response::Step(_) => "Step",
        Response::Snapshot(_) => "Snapshot",
        Response::UICanvasSnapshots(_) => "UICanvasSnapshots",
        Response::WorldDiff(_) => "WorldDiff",
        Response::NodeIds(_) => "NodeIds",
        Response::CameraStatus(_) => "CameraStatus",
        Response::InputState(_) => "InputState",
        Response::InputDiff(_) => "InputDiff",
        Response::RenderFrame(_) => "RenderFrame",
        Response::BakeNavMesh(_) => "BakeNavMesh",
        Response::ReloadScripts(_) => "ReloadScripts",
        Response::Progress(_) => "Progress",
        Response::FrameRate(_) => "FrameRate",
        Response::InspectionSession(_) => "InspectionSession",
        Response::Inspection(_) => "Inspection",
        Response::Flag(_) => "Flag",
        Response::ShutdownAck => "ShutdownAck",
        Response::Invalid(_) => "Invalid",
    }
}

impl InspectionTransport for IpcPlayBackend {
    /// The child's session, `None` when it cannot be reached -- see
    /// [`is_active`](Self::is_active).
    fn session(&self) -> Option<PlaySessionId> {
        if let Some(session) = self.session.get()
            && self.takes_requests()
        {
            return Some(session);
        }
        let failure = match self.call(Request::InspectionSession) {
            Ok(Response::InspectionSession(session)) => {
                self.session.set(session);
                return session;
            }
            Ok(other) => mismatch("InspectionSession", &other),
            Err(error) => error,
        };
        self.channel.borrow_mut().remember(failure.to_string());
        None
    }

    fn capture(&mut self, request: InspectionRequest) -> InspectionReply {
        self.inspection(request.domain.clone(), Request::Inspect { request })
    }

    fn command(&mut self, request: InspectionRequest) -> InspectionReply {
        self.inspection(request.domain.clone(), Request::InspectionCommand { request })
    }
}
