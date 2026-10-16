//! The line-framed wire format that carries [`PlayModeBackend`] calls between an
//! editor host and an out-of-process play child.
//!
//! One trait call is one frame in each direction: the host writes a
//! [`RequestEnvelope`] as a single line of compact JSON, the child answers with
//! a single-line [`ResponseEnvelope`] echoing the request id. Line framing keeps
//! the transport a plain pair of pipes -- no length prefixes, no shared memory --
//! and keeps a stalled or crashed child observable as a missing line rather than
//! a half-read message.
//!
//! Every method of the trait, including the defaulted ones, has a request
//! variant. A backend reached through this wire is therefore the same backend as
//! one reached directly: a defaulted "unsupported" body travels as an ordinary
//! [`PlayError`] rather than being hidden by the proxy.
//!
//! [`PlayModeBackend`]: crate::PlayModeBackend

use std::path::PathBuf;

use acacia_node::{NodeData, NodeFile};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::{
    LiveNodeEdit, NavBakeParams, NavBakeReport, PlayError, PlayInputState, PlayStepResult,
    PlayUiCanvasSnapshot, RenderedFrame, ScriptReloadResult,
};

/// A request paired with the id its answer must echo.
///
/// Ids are the host's to choose; the child only copies them back, so a host that
/// keeps one outstanding call at a time may simply count.
#[derive(Debug, Deserialize, Serialize)]
pub struct RequestEnvelope {
    pub id: u64,
    pub request: Request,
}

/// An answer, tagged with the id of the request that produced it.
///
/// The id is absent only when the request could not be read at all, which is the
/// one case where the child has no id to echo.
#[derive(Debug, Deserialize, Serialize)]
pub struct ResponseEnvelope {
    pub id: Option<u64>,
    pub response: Response,
}

impl ResponseEnvelope {
    /// An answer to the request numbered `id`.
    pub fn to(id: u64, response: Response) -> Self {
        Self {
            id: Some(id),
            response,
        }
    }

    /// An answer to a frame that could not be read as a request.
    pub fn invalid(message: impl Into<String>) -> Self {
        Self {
            id: None,
            response: Response::Invalid(message.into()),
        }
    }
}

/// One call across the wire: a trait method plus its arguments, owned.
///
/// Borrowed arguments become owned values here because a frame outlives the
/// caller's stack frame. The variants are named for the methods they carry.
#[derive(Debug, Deserialize, Serialize)]
pub enum Request {
    SetViewportSize {
        width: u32,
        height: u32,
    },
    Enter {
        world: NodeFile,
        project_root: PathBuf,
    },
    Step {
        frames: u32,
    },
    Exit,
    Snapshot,
    UiCanvasSnapshots,
    InputState,
    SendCommand {
        script: String,
        field: String,
        value: String,
    },
    SendInput {
        keys: Vec<String>,
    },
    SendText {
        text: String,
    },
    SendPointer {
        x: f32,
        y: f32,
        buttons: Vec<String>,
    },
    RenderFrame {
        world: NodeFile,
        project_root: PathBuf,
        width: u32,
        height: u32,
        output: PathBuf,
    },
    BakeNavmesh {
        vertices: Vec<f32>,
        indices: Vec<u32>,
        params: NavBakeParams,
    },
    ApplyNode {
        node: NodeData,
        edit: LiveNodeEdit,
    },
    ReloadScripts {
        project_root: PathBuf,
    },
    IsActive,
    ScriptsLoaded,
    /// Leave the service loop. The child answers [`Response::ShutdownAck`] and
    /// then stops reading, so a host can retire a child without closing the pipe
    /// out from under an in-flight call.
    Shutdown,
}

/// One answer across the wire.
///
/// The fallible methods share a variant per result type rather than one per
/// method: the request id, not the variant, is what pairs an answer with its
/// call. `Invalid` is the child reporting that a frame was not a request at all,
/// which no trait method can produce.
#[derive(Debug, Deserialize, Serialize)]
pub enum Response {
    /// Answer to the methods that return no value on success:
    /// `set_viewport_size`, `exit`, `send_command`, `send_input`, `send_text`,
    /// `send_pointer` and `apply_node`.
    Ack(Result<(), PlayError>),
    /// Answer to `enter` and `step`.
    Step(Result<PlayStepResult, PlayError>),
    Snapshot(Result<NodeFile, PlayError>),
    UiCanvasSnapshots(Result<Vec<PlayUiCanvasSnapshot>, PlayError>),
    InputState(Result<PlayInputState, PlayError>),
    RenderFrame(Result<RenderedFrame, PlayError>),
    BakeNavmesh(Result<NavBakeReport, PlayError>),
    ReloadScripts(Result<ScriptReloadResult, PlayError>),
    /// Answer to the infallible predicates `is_active` and `scripts_loaded`.
    Flag(bool),
    ShutdownAck,
    /// The frame could not be read as a request; the loop stays open.
    Invalid(String),
}

/// Encode one message as a protocol frame: compact JSON on a single line,
/// terminated by a newline.
///
/// JSON escapes newlines inside strings, so the returned frame contains exactly
/// one, at the end.
pub fn encode<T: Serialize>(message: &T) -> Result<String, serde_json::Error> {
    let mut frame = serde_json::to_string(message)?;
    frame.push('\n');
    Ok(frame)
}

/// Decode one protocol frame written by [`encode`].
///
/// Surrounding whitespace, the frame's own newline included, is ignored.
pub fn decode<T: DeserializeOwned>(frame: &str) -> Result<T, serde_json::Error> {
    serde_json::from_str(frame.trim())
}
