//! The line-framed wire format that carries [`PlayModeBackend`] calls between an
//! editor host and an out-of-process play child.
//!
//! One trait call is one frame in each direction: the host writes a
//! [`RequestEnvelope`] as a single line of compact JSON, the child answers with
//! a single-line [`ResponseEnvelope`] echoing the request id. Input is the one
//! exception: it travels one-way, in an envelope without an id, and is never
//! answered. Line framing keeps the transport a plain pair of pipes -- no length
//! prefixes, and no pixels: frames go through [`crate::frame_ring`] -- and keeps
//! a stalled or crashed child observable as a missing line rather than a
//! half-read message.
//!
//! Every method of the trait, including the defaulted ones, has a request
//! variant. A backend reached through this wire is therefore the same backend as
//! one reached directly: a defaulted "unsupported" body travels as an ordinary
//! [`PlayError`] rather than being hidden by the proxy.
//!
//! [`PlayModeBackend`]: crate::PlayModeBackend

use std::path::PathBuf;

use acacia_asset::RuntimeRole;
use acacia_inspection::{InspectionReply, InspectionRequest, PlaySessionId};
use acacia_node::{NodeData, NodeFile, UnloadedComponent};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::{
    FrameDescriptor, LiveNodeEdit, NavBakeParams, NavBakeReport, PlayError, PlayInput, PlayInputState, PlayLaunchValue,
    PlayProgress, PlayRunMode, PlayStepResult, PlayUICanvasSnapshot, PlayViewport, PlayWorldDiff, PlayWorldQuery,
    PresentTarget, RenderedFrame, ScriptReloadResult,
};

/// A request paired with the id its answer must echo, or with no id when the
/// host wants no answer at all.
///
/// Ids are the host's to choose; the child only copies them back, so a host that
/// keeps one outstanding call at a time may simply count. An envelope without an
/// id is a one-way message: the child acts on it and writes nothing, so it can
/// never be mistaken for the answer to the call behind it.
#[derive(Debug, Deserialize, Serialize)]
pub struct RequestEnvelope {
    pub id: Option<u64>,
    pub request: Request,
}

impl RequestEnvelope {
    /// A call whose answer must echo `id`.
    pub fn call(id: u64, request: Request) -> Self {
        Self { id: Some(id), request }
    }

    /// A message the child never answers.
    pub fn oneway(request: Request) -> Self {
        Self { id: None, request }
    }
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
        Self { id: Some(id), response }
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
    SetViewport {
        viewport: PlayViewport,
    },
    Enter {
        world: NodeFile,
        project_root: PathBuf,
        launch_values: Vec<PlayLaunchValue>,
        unloaded_components: Vec<UnloadedComponent>,
    },
    Step {
        frames: u32,
    },
    Exit,
    Snapshot,
    UICanvasSnapshots,
    SnapshotSince {
        query: PlayWorldQuery,
    },
    CameraStatus,
    InputState,
    InputStateSince {
        query: crate::PlayInputQuery,
    },
    SendCommand {
        script: String,
        field: String,
        value: String,
    },
    /// Sent one-way: the editor never waits on the game to take an input.
    Input(PlayInput),
    RenderFrame {
        world: NodeFile,
        project_root: PathBuf,
        width: u32,
        height: u32,
        output: PathBuf,
    },
    BakeNavMesh {
        vertices: Vec<f32>,
        indices: Vec<u32>,
        params: NavBakeParams,
    },
    ApplyNode {
        node: NodeData,
        edit: LiveNodeEdit,
    },
    DeleteNodes {
        ids: Vec<uuid::Uuid>,
    },
    DuplicateNodes {
        ids: Vec<uuid::Uuid>,
    },
    ReloadScripts {
        project_root: PathBuf,
    },
    RefreshImports,
    SetPresent {
        present: PresentTarget,
    },
    /// The slot memories described by `descriptor`, which travel ahead of this
    /// request on the frame handle channel, never on this wire.
    ShareFrameSlots {
        descriptor: FrameDescriptor,
    },
    SetRunMode {
        mode: PlayRunMode,
    },
    Poll {
        world: Option<PlayWorldQuery>,
    },
    TargetFrameRate,
    InspectionSession,
    Inspect {
        request: InspectionRequest,
    },
    InspectionCommand {
        request: InspectionRequest,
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
/// call. `Invalid` is what no trait method can produce: without an id, the child
/// reports that a frame was not a request at all; with one, that the answer to
/// that call cannot travel.
#[derive(Debug, Deserialize, Serialize)]
pub enum Response {
    /// Answer to the methods that return no value on success:
    /// `set_viewport`, `exit`, `send_command`, `send_input`, `apply_node`, `delete_nodes`,
    /// `refresh_imports`, `set_present`, `share_frame_slots` and `set_run_mode`.
    Ack(Result<(), PlayError>),
    /// Answer to `enter`. It names the role of the program that answers, which
    /// the host compares with the role of the game it started.
    Entered {
        role: RuntimeRole,
        result: Result<PlayStepResult, PlayError>,
    },
    /// Answer to `step`.
    Step(Result<PlayStepResult, PlayError>),
    Snapshot(Result<NodeFile, PlayError>),
    UICanvasSnapshots(Result<Vec<PlayUICanvasSnapshot>, PlayError>),
    WorldDiff(Result<PlayWorldDiff, PlayError>),
    NodeIds(Result<Vec<uuid::Uuid>, PlayError>),
    CameraStatus(Option<String>),
    InputState(Result<PlayInputState, PlayError>),
    InputDiff(Result<crate::PlayInputDiff, PlayError>),
    RenderFrame(Result<RenderedFrame, PlayError>),
    BakeNavMesh(Result<NavBakeReport, PlayError>),
    ReloadScripts(Result<ScriptReloadResult, PlayError>),
    Progress(Result<PlayProgress, PlayError>),
    FrameRate(Option<u32>),
    InspectionSession(Option<PlaySessionId>),
    Inspection(InspectionReply),
    /// Answer to the infallible predicates `is_active` and `scripts_loaded`.
    Flag(bool),
    ShutdownAck,
    /// The frame could not be read as a request, or its answer cannot travel;
    /// the loop stays open.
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
