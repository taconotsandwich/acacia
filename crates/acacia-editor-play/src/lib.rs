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

// The host side of that wire: a backend that answers every trait call by asking
// a child process. It sits beside the trait, not behind a feature, so a host
// installs an out-of-process backend exactly the way it installs an in-process
// one.
pub mod ipc_backend;

// Which child a host spawns, and what play is when there is none. Every editor
// host resolves the child the same way, so they share one resolution rather than
// each carrying a copy of it.
mod play_child;

pub use play_child::PlayChild;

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

/// Result of entering play or advancing frames.
#[derive(Clone, Debug, Default, Deserialize, Serialize)]
pub struct PlayStepResult {
    /// Total frames advanced since `enter` (monotonic across `step` calls).
    pub frame: u64,
    /// Logs produced during this call, in order.
    pub logs: Vec<PlayLog>,
}

#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
pub struct PlayInputState {
    pub keyboard_down: Vec<String>,
    pub keyboard_held: Vec<String>,
    pub keyboard_up: Vec<String>,
    pub keyboard_text: String,
    pub mouse_down: Vec<String>,
    pub mouse_held: Vec<String>,
    pub mouse_up: Vec<String>,
    pub mouse_position: [f32; 2],
    pub mouse_delta: [f32; 2],
    pub pending_events: usize,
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

    /// Advance `frames` deterministic fixed-step frames. Errors if not active.
    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError>;

    /// Stop the session and tear down the live world. No-op if not active.
    fn exit(&mut self) -> Result<(), PlayError>;

    /// Serialize the current live world back to a [`NodeFile`] so an agent can
    /// read component values the simulation produced. Errors if not active.
    fn snapshot(&self) -> Result<NodeFile, PlayError>;

    fn ui_canvas_snapshots(&self) -> Result<Vec<PlayUiCanvasSnapshot>, PlayError> {
        Ok(Vec::new())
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

    /// Drive the live session's keyboard so that, for the next
    /// [`step`](Self::step), exactly `keys` are held — the headless "input" path
    /// for real-time, input-driven games. The backend acts as a virtual keyboard
    /// feeding raw device state, so a script reading the normal
    /// `Keyboard.Current.IsPressed(..)` API receives input with no window: the
    /// agent *is* the player. This is the action-game counterpart to
    /// [`send_command`](Self::send_command)'s command-driven channel.
    ///
    /// `keys` are bare control names (e.g. `"Space"`, `"ArrowLeft"`, `"A"`),
    /// matching the `Key` enum the engine's keyboard API uses; passing an empty
    /// slice releases all keys. State persists until the next call, so an agent
    /// holds a key by repeating it each step and releases it by omitting it.
    /// Errors if not active.
    ///
    /// The default implementation reports that input injection is unsupported,
    /// so observe-only backends and test doubles need not implement it.
    fn send_input(&mut self, keys: &[String]) -> Result<(), PlayError> {
        let _ = keys;
        Err(PlayError::backend(
            "this play backend does not support input injection",
        ))
    }

    /// Send text inserted into the live session's keyboard for the next
    /// [`step`](Self::step). This feeds `Keyboard.Current.ReadText()` rather
    /// than pretending inserted text is a physical key name, so text-entry UI and
    /// held-key gameplay controls can be handled independently.
    ///
    /// The default implementation reports that text injection is unsupported.
    fn send_text(&mut self, text: &str) -> Result<(), PlayError> {
        let _ = text;
        Err(PlayError::backend(
            "this play backend does not support text input injection",
        ))
    }

    /// Drive the live session's mouse so that, for the next [`step`](Self::step),
    /// the cursor is at `(x, y)` and exactly `buttons` are held — the pointer
    /// counterpart to [`send_input`](Self::send_input). `buttons` are bare names
    /// under `Mouse/` (e.g. `"LeftButton"`); an empty slice releases all. This is
    /// what the editor's play viewport forwards a real click to, and what an
    /// agent uses to click in a running game with no window. Errors if not
    /// active.
    ///
    /// The default implementation reports that pointer injection is unsupported,
    /// so observe-only backends and test doubles need not implement it.
    fn send_pointer(&mut self, x: f32, y: f32, buttons: &[String]) -> Result<(), PlayError> {
        let _ = (x, y, buttons);
        Err(PlayError::backend(
            "this play backend does not support pointer injection",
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

    /// Whether a play session is currently active.
    fn is_active(&self) -> bool;

    /// Whether the active play session has loaded managed scripts.
    fn scripts_loaded(&self) -> bool;
}
