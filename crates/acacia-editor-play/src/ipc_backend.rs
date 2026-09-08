//! An out-of-process [`PlayModeBackend`]: a proxy that forwards every trait call
//! to a child process over the line-framed [`ipc`](crate::ipc) protocol.
//!
//! The proxy adds no policy of its own. One call is one request frame out and
//! one answer frame back, in order, over one pair of pipes, so a backend reached
//! through this type is the backend the child owns -- including its refusals,
//! which travel as ordinary [`PlayError`] values rather than being reinterpreted
//! here.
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

use std::cell::RefCell;
use std::ffi::OsString;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::Duration;

use acacia_node::{NodeData, NodeFile};

use crate::ipc::{Request, Response};
use crate::{
    NavBakeParams, NavBakeReport, PlayError, PlayInputState, PlayModeBackend, PlayStepResult,
    PlayUiCanvasSnapshot, RenderedFrame, ScriptReloadResult,
};

use channel::Channel;

mod channel;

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
}

impl IpcPlayBackend {
    /// Spawn `child` and speak the protocol to it over its standard streams.
    ///
    /// Standard error is inherited rather than captured: a child's diagnostics
    /// belong on the host's console, and reading a second pipe would be one more
    /// thing to drain before the child can exit.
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
        let mut process = Command::new(child)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()
            .map_err(|error| {
                PlayError::backend(format!(
                    "the play child at {} could not be started: {error}",
                    child.display()
                ))
            })?;
        let (Some(answers), Some(requests)) = (process.stdout.take(), process.stdin.take()) else {
            let _ = process.kill();
            let _ = process.wait();
            return Err(PlayError::backend(format!(
                "the play child at {} was started without both pipes",
                child.display()
            )));
        };
        Ok(Self::over_transport(
            answers,
            requests,
            Some(process),
            timeout,
        ))
    }

    /// Spawn the child named by [`CHILD_PATH_VAR`].
    pub fn from_env() -> Result<Self, PlayError> {
        let child = configured_child(std::env::var_os(CHILD_PATH_VAR))?;
        Self::spawn(&child)
    }

    /// Speak the protocol over an already-open transport.
    ///
    /// `answers` carries the child's frames in, `requests` carries this host's
    /// frames out, and `child` is the process behind them when there is one: it
    /// is what a failed call consults for an exit status and what dropping the
    /// backend reaps. A test passes a socket pair and no process, which is how
    /// the forwarding rules are pinned without an engine. `timeout` bounds the
    /// wait for each answer.
    pub(crate) fn over_transport(
        answers: impl Read + Send + 'static,
        requests: impl Write + Send + 'static,
        child: Option<Child>,
        timeout: Duration,
    ) -> Self {
        Self {
            channel: RefCell::new(Channel::new(
                Box::new(answers),
                Box::new(requests),
                child,
                timeout,
            )),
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

    /// Retire the child and report the status it exited with.
    ///
    /// Dropping the backend does exactly this and discards the status; a caller
    /// that wants to see the child's fate -- a test asserting nothing was left
    /// running, above all -- shuts it down by hand instead.
    pub fn shutdown(mut self) -> Option<ExitStatus> {
        self.channel.get_mut().close()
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

    /// Forward a request whose method reports advanced frames.
    fn step_result(&self, request: Request) -> Result<PlayStepResult, PlayError> {
        match self.call(request)? {
            Response::Step(result) => result,
            other => Err(mismatch("Step", &other)),
        }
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
        self.channel.get_mut().close();
    }
}

impl PlayModeBackend for IpcPlayBackend {
    fn set_viewport_size(&mut self, width: u32, height: u32) -> Result<(), PlayError> {
        self.ack(Request::SetViewportSize { width, height })
    }

    fn enter(
        &mut self,
        world: &NodeFile,
        project_root: &Path,
    ) -> Result<PlayStepResult, PlayError> {
        self.step_result(Request::Enter {
            world: world.clone(),
            project_root: project_root.to_path_buf(),
        })
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError> {
        self.step_result(Request::Step { frames })
    }

    fn exit(&mut self) -> Result<(), PlayError> {
        self.ack(Request::Exit)
    }

    fn snapshot(&self) -> Result<NodeFile, PlayError> {
        match self.call(Request::Snapshot)? {
            Response::Snapshot(result) => result,
            other => Err(mismatch("Snapshot", &other)),
        }
    }

    fn ui_canvas_snapshots(&self) -> Result<Vec<PlayUiCanvasSnapshot>, PlayError> {
        match self.call(Request::UiCanvasSnapshots)? {
            Response::UiCanvasSnapshots(result) => result,
            other => Err(mismatch("UiCanvasSnapshots", &other)),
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

    fn send_input(&mut self, keys: &[String]) -> Result<(), PlayError> {
        self.ack(Request::SendInput {
            keys: keys.to_vec(),
        })
    }

    fn send_text(&mut self, text: &str) -> Result<(), PlayError> {
        self.ack(Request::SendText {
            text: text.to_owned(),
        })
    }

    fn send_pointer(&mut self, x: f32, y: f32, buttons: &[String]) -> Result<(), PlayError> {
        self.ack(Request::SendPointer {
            x,
            y,
            buttons: buttons.to_vec(),
        })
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

    fn bake_navmesh(
        &mut self,
        vertices: &[f32],
        indices: &[u32],
        params: &NavBakeParams,
    ) -> Result<NavBakeReport, PlayError> {
        let request = Request::BakeNavmesh {
            vertices: vertices.to_vec(),
            indices: indices.to_vec(),
            params: params.clone(),
        };
        match self.call(request)? {
            Response::BakeNavmesh(result) => result,
            other => Err(mismatch("BakeNavmesh", &other)),
        }
    }

    fn apply_node(&mut self, node: &NodeData) -> Result<(), PlayError> {
        self.ack(Request::ApplyNode { node: node.clone() })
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
        Response::Step(_) => "Step",
        Response::Snapshot(_) => "Snapshot",
        Response::UiCanvasSnapshots(_) => "UiCanvasSnapshots",
        Response::InputState(_) => "InputState",
        Response::RenderFrame(_) => "RenderFrame",
        Response::BakeNavmesh(_) => "BakeNavmesh",
        Response::ReloadScripts(_) => "ReloadScripts",
        Response::Flag(_) => "Flag",
        Response::ShutdownAck => "ShutdownAck",
        Response::Invalid(_) => "Invalid",
    }
}
