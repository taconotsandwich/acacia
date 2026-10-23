//! Play-mode backend abstraction owned by the editor session and implemented by
//! the runtime backend.
//!
//! The trait deals only in editor-owned data contracts, so it is object-safe
//! and adds no engine-package dependency to the editor session aggregate.

use std::path::{Path, PathBuf};

use acacia_node::{NodeData, NodeFile};
use serde::{Deserialize, Serialize};

// The backend conformance suite ships in the library -- not behind `cfg(test)`
// and not behind a cargo feature -- so a crate that owns a backend can run the
// same cases from its own tests. That is what lets an in-process backend and an
// out-of-process proxy be held to one contract.
#[doc(hidden)]
pub mod backend_contract;

// The wire format the out-of-process play child speaks. It lives beside the
// trait rather than in the child crate because the child depends on this crate
// for the trait, so only this direction is free of a dependency cycle.
pub mod ipc;

// The frames the child renders travel beside that wire, never through it: a
// shared-memory ring both processes map, so a frame costs no message and
// neither side waits on the other.
pub mod frame_ring;

mod frame_descriptor;

// When both processes share one adapter, the ring's slots are GPU textures, and
// their memory reaches the child over a channel beside the wire too.
pub mod frame_handles;

// The host side of that wire: a backend that answers every trait call by asking
// a child process. It sits beside the trait, not behind a feature, so a host
// installs an out-of-process backend exactly the way it installs an in-process
// one.
pub mod ipc_backend;

// Which child a host spawns, and what play is when there is none. Every editor
// host resolves the child the same way, so they share one resolution rather than
// each carrying a copy of it.
mod play_child;

// The cursor a game asks for travels with what its loop did, and the Game
// View holds it for the game.
mod cursor;

// What the editor feeds a session as input, keys to gamepads.
mod input;

// Whether the game takes text travels like its cursor, and the Game View
// opens the editor window's input method for it.
mod text_input;

// The running world travels to the editor as what changed since the editor
// last heard, and only while one of its panels shows it.
mod world_diff;

pub use cursor::{PlayCursor, PlayCursorIcon, PlayCursorLock};
pub use frame_descriptor::FrameDescriptor;
pub use frame_handles::SharedFrameSlots;
pub use input::{PlayComposition, PlayGamepadValue, PlayInput, PlayInputState};
pub use play_child::PlayChild;
pub use text_input::PlayTextInput;
pub use world_diff::{
    PlayWorldDiff, PlayWorldMirror, PlayWorldQuery, PlayWorldTracker, PlayWorldView,
};

#[cfg(test)]
#[path = "tests/lib/mod.rs"]
mod tests;

/// Lifecycle state owned exclusively by `EditorSession`.
///
/// Shell and live-control surfaces read this value as a projection; they do not
/// retain mutable state handles. Transitional states keep those projections from
/// reporting a stable mode while the runtime is being acquired or released.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PlaySessionState {
    #[default]
    Stopped,
    Starting,
    Playing,
    Paused,
    Stepping,
    Stopping,
    Failed,
}

impl PlaySessionState {
    pub fn is_active(self) -> bool {
        matches!(
            self,
            Self::Starting | Self::Playing | Self::Paused | Self::Stepping | Self::Stopping
        )
    }

    pub fn is_paused(self) -> bool {
        matches!(self, Self::Paused)
    }

    pub fn can_enter(self) -> bool {
        matches!(self, Self::Stopped | Self::Failed)
    }

    pub fn can_stop(self) -> bool {
        self.is_active()
    }

    pub fn can_toggle_pause(self) -> bool {
        matches!(self, Self::Playing | Self::Paused)
    }

    pub fn toggled_pause(self) -> Option<Self> {
        match self {
            Self::Playing => Some(Self::Paused),
            Self::Paused => Some(Self::Playing),
            _ => None,
        }
    }

    /// Stable mode name exposed by the editor application API.
    pub fn editor_mode_name(self) -> &'static str {
        match self {
            Self::Paused => "Paused",
            Self::Starting | Self::Playing | Self::Stepping => "Playing",
            Self::Stopped | Self::Stopping | Self::Failed => "Edit",
        }
    }
}

/// Severity of a [`PlayLog`] line surfaced to the editor console.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum PlayLogLevel {
    Info,
    Warn,
    Error,
}

/// A log line emitted by the running play session.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct PlayLog {
    pub level: PlayLogLevel,
    pub message: String,
    pub source: String,
}

impl PlayLog {
    pub fn new(level: PlayLogLevel, message: impl Into<String>, source: impl Into<String>) -> Self {
        Self {
            level,
            message: message.into(),
            source: source.into(),
        }
    }

    pub fn info(message: impl Into<String>) -> Self {
        Self::new(PlayLogLevel::Info, message, "play")
    }

    pub fn error(message: impl Into<String>) -> Self {
        Self::new(PlayLogLevel::Error, message, "play")
    }
}

/// The Game View a play session draws into, as the game sees its window: the
/// size in pixels, the display scale the editor draws it at, and whether it
/// holds the editor's input focus.
#[derive(Clone, Copy, Debug, PartialEq, Deserialize, Serialize)]
pub struct PlayViewport {
    pub width: u32,
    pub height: u32,
    pub scale_factor: f64,
    pub focused: bool,
}

impl Default for PlayViewport {
    /// A window the player has just opened: focused, at scale 1.
    fn default() -> Self {
        Self {
            width: 1280,
            height: 720,
            scale_factor: 1.0,
            focused: true,
        }
    }
}

/// Where a play session shows its frames: the [`frame_ring`] the editor created
/// at `ring_path`, holding frames described by `descriptor` that the editor
/// draws at `scale`. The game sees that size and scale as its window.
#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct PresentTarget {
    pub ring_path: PathBuf,
    #[serde(flatten)]
    pub descriptor: FrameDescriptor,
    pub scale: f64,
}

/// Result of entering play or advancing frames.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct PlayStepResult {
    /// Total frames advanced since `enter` (monotonic across `step` calls).
    pub frame: u64,
    /// Logs produced during this call, in order.
    pub logs: Vec<PlayLog>,
}

/// Whether a session's own loop advances the game.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Deserialize, Serialize)]
pub enum PlayRunMode {
    /// The loop ticks the game once per frame of the player's frame rate.
    Running,
    /// The game advances only by [`PlayModeBackend::step`].
    #[default]
    Paused,
}

/// What a session's own loop did since the last [`PlayModeBackend::poll`].
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct PlayProgress {
    /// Total frames advanced since `enter`.
    pub frame: u64,
    /// Logs produced since the last poll, in order.
    pub logs: Vec<PlayLog>,
    /// Why the loop stopped ticking, reported once: a script panic ends the
    /// session the way a failed [`PlayModeBackend::step`] does.
    pub runtime_error: Option<String>,
    /// What changed in the world, when the poll asked for it, or why it
    /// could not be read.
    pub world: Option<Result<PlayWorldDiff, String>>,
    /// The camera the game draws with, described for the Game View, when it
    /// changed since the last poll.
    pub camera_status: Option<String>,
    /// The cursor the game asks its window for, when it changed since the
    /// last poll.
    pub cursor: Option<PlayCursor>,
    /// The text input the game asks its window for, when it changed since
    /// the last poll.
    pub text_input: Option<PlayTextInput>,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct PlayUiCanvasSnapshot {
    pub node_id: uuid::Uuid,
    /// Opaque presentation bytes, validated and restored by the UI package.
    pub presentation: Vec<u8>,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub enum ScriptReloadMode {
    Patch,
    Full,
}

#[derive(Clone, Debug, Eq, PartialEq, Deserialize, Serialize)]
pub struct ScriptReloadResult {
    pub mode: ScriptReloadMode,
    pub message: String,
}

/// Result of rendering a world to an image file. Lets a headless agent confirm
/// a frame was actually produced (and roughly what is in it) without a display.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct RenderedFrame {
    /// Absolute path of the written image.
    pub path: std::path::PathBuf,
    pub width: u32,
    pub height: u32,
    /// True if the frame has visible content beyond a single flat clear color
    /// (i.e. the rendered pixels are not all identical).
    pub non_blank: bool,
    /// Mean luminance in `0.0..=1.0` — a cheap "did anything light up" signal.
    pub mean_luma: f32,
}

/// Agent + voxel parameters for a navmesh bake. Every field is optional; the
/// backend fills unset fields with Recast-style defaults. Kept as plain
/// `Option<f32>`s so the authoring host stays free of any navigation dependency.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct NavBakeParams {
    /// Horizontal voxel size. Smaller = more accurate, slower.
    pub cell_size: Option<f32>,
    /// Vertical voxel size.
    pub cell_height: Option<f32>,
    /// Agent radius (navmesh erosion distance from walls).
    pub agent_radius: Option<f32>,
    /// Agent height (minimum walkable clearance).
    pub agent_height: Option<f32>,
    /// Maximum step height the agent can climb without a ramp.
    pub agent_step_height: Option<f32>,
    /// Maximum walkable slope, in degrees (converted to radians by the backend).
    pub agent_max_slope_degrees: Option<f32>,
    /// When set, both upward- and downward-facing triangles are eligible to
    /// become walkable. Useful for agent-supplied geometry whose winding is
    /// inconsistent. Defaults to `false` (only upward faces) in the backend.
    pub two_sided_surfaces: Option<bool>,
}

/// Result of baking a navmesh from input geometry: enough for an agent to
/// confirm the bake produced a usable mesh without reading the binary blob.
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct NavBakeReport {
    /// Number of convex polygons in the baked navmesh.
    pub polygon_count: usize,
    /// Number of polygon-mesh vertices.
    pub vertex_count: usize,
    /// Axis-aligned bounds of the navmesh (min corner).
    pub bounds_min: [f32; 3],
    /// Axis-aligned bounds of the navmesh (max corner).
    pub bounds_max: [f32; 3],
}

/// The part of a node one authoring edit changed. Edit-during-play applies
/// only that part to the running node, so every other part keeps the state the
/// game gave it.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub enum LiveNodeEdit {
    /// The node's active flag.
    Active,
    /// The node's local transform.
    Transform,
    /// The fields of the component stored under this key.
    ComponentFields(String),
    /// The enable bit of the component stored under this key.
    ComponentEnabled(String),
    /// The node's scripts and references, which managed play reconciles as one.
    Scripts,
    /// The component stored under this key, which the node no longer has.
    ComponentRemoved(String),
    /// The node's name.
    Name,
}

/// Failure modes a [`PlayModeBackend`] can report to the host.
#[derive(Debug, thiserror::Error, Deserialize, Serialize)]
pub enum PlayError {
    #[error("no play session is active")]
    NotActive,
    #[error("a play session is already active")]
    AlreadyActive,
    /// A native plugin the project declares has no compiled dev dylib, so play
    /// cannot start until that crate is built.
    ///
    /// This refusal is a variant rather than a phrase because a host recovers
    /// from it: the editor shell offers the plugin build instead of a dead end,
    /// and it decides that by matching this variant. It carries everything such
    /// a host needs -- which plugin, which artifact was missing, which crate
    /// builds it -- and it is serialized like every other variant, so it
    /// survives the play child's wire unchanged.
    #[error(
        "native plugin '{plugin}' has no compiled dylib at {}; build it with `cargo build` in {} before entering play",
        .dylib.display(),
        .crate_dir.display()
    )]
    NativePluginNotBuilt {
        plugin: String,
        dylib: PathBuf,
        crate_dir: PathBuf,
    },
    #[error("project Rust scripts require a build in {}: {reason}", .project_root.display())]
    NativeScriptsNotBuilt {
        project_root: PathBuf,
        reason: String,
    },
    /// The session cannot use the GPU textures a ring's slots live in: the
    /// processes run on different adapters, or a driver refused the memory.
    /// A host shows the session's frames through a ring in memory instead.
    #[error("the play session cannot share frame textures: {0}")]
    FramesNotShared(String),
    #[error("{0}")]
    Backend(String),
}

impl PlayError {
    pub fn backend(message: impl Into<String>) -> Self {
        PlayError::Backend(message.into())
    }
}

/// A runtime that powers headless editor play mode.
///
/// Implementations own a live engine world. The host drives the session through
/// these calls and forwards the resulting logs to the editor console and the
/// readback [`NodeFile`] to agents. Object-safe by construction.
pub trait PlayModeBackend: std::fmt::Debug {
    /// Set the play viewport before the next play tick. A backend that exposes
    /// runtime window APIs must make it visible to gameplay as the active
    /// window: its size, its scale factor and whether it is focused.
    fn set_viewport(&mut self, viewport: PlayViewport) -> Result<(), PlayError>;

    /// Begin play on `world`, loading it into a fresh live world rooted at
    /// `project_root` (used to resolve assets/scripts/csharp) and running entry
    /// lifecycle. Returns initial logs. Errors if a session is already active.
    fn enter(&mut self, world: &NodeFile, project_root: &Path)
        -> Result<PlayStepResult, PlayError>;

    /// Advance `frames` deterministic fixed-step frames. Errors if not active,
    /// and while the session's own loop is running (see
    /// [`set_run_mode`](Self::set_run_mode)).
    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError>;

    /// Stop the session and tear down the live world. No-op if not active.
    fn exit(&mut self) -> Result<(), PlayError>;

    /// Serialize the current live world back to a [`NodeFile`] so an agent can
    /// read component values the simulation produced. Errors if not active.
    fn snapshot(&self) -> Result<NodeFile, PlayError>;

    fn ui_canvas_snapshots(&self) -> Result<Vec<PlayUiCanvasSnapshot>, PlayError> {
        Ok(Vec::new())
    }

    /// What changed in the live world since the editor's `query.since`
    /// revision, in the form `query.view` shows it. Errors if not active.
    ///
    /// The default implementation keeps no record of what it sent, so it
    /// answers with the whole world every time.
    fn snapshot_since(&mut self, query: PlayWorldQuery) -> Result<PlayWorldDiff, PlayError> {
        let nodes = self.snapshot()?.nodes;
        let ui_canvases = if query.view.ui_canvases {
            Some(self.ui_canvas_snapshots()?)
        } else {
            None
        };
        Ok(PlayWorldDiff::whole(query, nodes, ui_canvases))
    }

    /// The camera the session draws its frames with, described for the Game
    /// View, or `None` when it draws none.
    fn camera_status(&self) -> Option<String> {
        None
    }

    /// The cursor the game asks its window for.
    fn cursor(&self) -> PlayCursor {
        PlayCursor::default()
    }

    /// The text input the game asks its window for.
    fn text_input(&self) -> PlayTextInput {
        PlayTextInput::default()
    }

    fn input_state(&self) -> Result<PlayInputState, PlayError> {
        Err(PlayError::backend(
            "this play backend does not expose input state",
        ))
    }

    /// Deliver `value` into a live script's public string `field` so the running
    /// script reads it on the next [`step`](Self::step). This is the headless
    /// "input" channel for turn-based / command-driven games (e.g. feeding a
    /// chess move): there is no keyboard, so an agent injects commands instead.
    ///
    /// `script` is the script class name as it appears in the world `scripts`
    /// table; `field` is a public `string` field on that script. Errors if not
    /// active, if the script/field is unknown, or if the backend cannot inject.
    ///
    /// The default implementation reports that injection is unsupported, so
    /// backends that only observe (and test doubles) need not implement it.
    fn send_command(&mut self, script: &str, field: &str, value: &str) -> Result<(), PlayError> {
        let _ = (script, field, value);
        Err(PlayError::backend(
            "this play backend does not support command injection",
        ))
    }

    /// Queue one input event for the next [`step`](Self::step), behind every
    /// event queued before it -- the headless "input" path for real-time,
    /// input-driven games. The backend acts as a virtual keyboard and mouse
    /// feeding raw device state, so a script reading the normal
    /// `Keyboard.Current.IsPressed(..)` API receives input with no window: the
    /// agent *is* the player. This is the action-game counterpart to
    /// [`send_command`](Self::send_command)'s command-driven channel.
    ///
    /// Held keys and buttons persist until the next event of the same kind, so
    /// an agent holds a key by repeating it each step and releases it by
    /// omitting it. A backend in another process takes the event without
    /// answering; an event the game refuses is reported in the logs of the next
    /// step instead. Errors if not active.
    ///
    /// The default implementation reports that input injection is unsupported,
    /// so observe-only backends and test doubles need not implement it.
    fn send_input(&mut self, input: PlayInput) -> Result<(), PlayError> {
        let _ = input;
        Err(PlayError::backend(
            "this play backend does not support input injection",
        ))
    }

    /// Render `world` to an image file at `output` (a headless "screenshot") so
    /// an agent can *see* what it is building, not just read state back. Renders
    /// offscreen — no window required. `project_root` resolves any world assets.
    ///
    /// The default implementation reports that rendering is unsupported, so
    /// non-rendering backends and test doubles need not implement it.
    fn render_frame(
        &mut self,
        world: &NodeFile,
        project_root: &Path,
        width: u32,
        height: u32,
        output: &Path,
    ) -> Result<RenderedFrame, PlayError> {
        let _ = (world, project_root, width, height, output);
        Err(PlayError::backend(
            "this play backend does not support headless rendering",
        ))
    }

    /// Bake a navmesh from triangle geometry — the headless authoring path for
    /// navigation. `vertices` is flat `x, y, z` triples; `indices` is triangle
    /// indices (3 per triangle) into those vertices. Unlike the play methods
    /// this needs no active session: it is a pure CPU bake, so an agent can ask
    /// the editor to bake nav over arbitrary geometry and read back the mesh
    /// stats. Errors on malformed geometry or if the backend has no navigation
    /// support.
    ///
    /// The default implementation reports that baking is unsupported, so
    /// observe-only backends and test doubles need not implement it.
    fn bake_navmesh(
        &mut self,
        vertices: &[f32],
        indices: &[u32],
        params: &NavBakeParams,
    ) -> Result<NavBakeReport, PlayError> {
        let _ = (vertices, indices, params);
        Err(PlayError::backend(
            "this play backend does not support navmesh baking",
        ))
    }

    /// Apply the part of one authoring node that `edit` names into the active
    /// play world, leaving the rest of the live node as play has it. The editor
    /// uses this for edit-during-play after the authoring state accepts an
    /// inspector write.
    fn apply_node(&mut self, node: &NodeData, edit: &LiveNodeEdit) -> Result<(), PlayError> {
        let _ = (node, edit);
        Err(PlayError::backend(
            "this play backend does not support live node edits",
        ))
    }

    /// Delete nodes and their subtrees from the active world.
    fn delete_nodes(&mut self, ids: &[uuid::Uuid]) -> Result<(), PlayError> {
        let _ = ids;
        Err(PlayError::backend(
            "this play backend does not support node deletion",
        ))
    }

    /// Duplicate subtrees, returning their new root ids in request order.
    fn duplicate_nodes(&mut self, ids: &[uuid::Uuid]) -> Result<Vec<uuid::Uuid>, PlayError> {
        let _ = ids;
        Err(PlayError::backend(
            "this play backend does not support node duplication",
        ))
    }

    /// Reload the active play session's managed scripts after Build Scripts has
    /// produced a new assembly. Implementations that own CoreCLR must keep the
    /// reload inside the live play session so the editor never re-initializes the
    /// process-global runtime.
    fn reload_scripts(&mut self, project_root: &Path) -> Result<ScriptReloadResult, PlayError> {
        let _ = project_root;
        Err(PlayError::backend(
            "this play backend does not support script reload",
        ))
    }

    /// Show the session's frames through `present`: from the next `enter`, or
    /// from the next frame when a session is active. A new target replaces the
    /// one before it, as a resized Game View does; `exit` clears it, because
    /// the ring it names goes away with the session.
    fn set_present(&mut self, present: PresentTarget) -> Result<(), PlayError> {
        let _ = present;
        Err(PlayError::backend(
            "this play backend does not present frames",
        ))
    }

    /// Take the memory of the GPU textures behind the slots of the ring
    /// `slots.descriptor` describes, before that ring is presented into. A backend
    /// that cannot use them answers [`PlayError::FramesNotShared`], here or
    /// when the ring is presented into.
    fn share_frame_slots(&mut self, slots: SharedFrameSlots) -> Result<(), PlayError> {
        let _ = slots;
        Err(PlayError::FramesNotShared(
            "this play backend does not take frame textures".to_string(),
        ))
    }

    /// Let the session's own loop tick the game (`Running`), or hold it for
    /// [`step`](Self::step) (`Paused`). A session starts paused.
    ///
    /// The default implementation reports that the backend has no loop of its
    /// own, so a host that gets this refusal advances the game by stepping it.
    fn set_run_mode(&mut self, mode: PlayRunMode) -> Result<(), PlayError> {
        let _ = mode;
        Err(PlayError::backend(
            "this play backend has no loop of its own",
        ))
    }

    /// What the session's own loop did since the last poll: the frame it has
    /// reached, the logs it produced, and the error that stopped it, if one did.
    /// It answers `world` as [`snapshot_since`](Self::snapshot_since) does, so
    /// the world rides on the poll rather than on a call of its own.
    fn poll(&mut self, world: Option<PlayWorldQuery>) -> Result<PlayProgress, PlayError> {
        let _ = world;
        Err(PlayError::backend(
            "this play backend has no loop of its own",
        ))
    }

    /// The frame rate the session's player settings ask for, when they name
    /// one. A loop that ticks this backend paces itself by it.
    fn target_frame_rate(&self) -> Option<u32> {
        None
    }

    /// Whether a play session is currently active.
    fn is_active(&self) -> bool;

    /// Whether the active play session has loaded managed scripts.
    fn scripts_loaded(&self) -> bool;
}
