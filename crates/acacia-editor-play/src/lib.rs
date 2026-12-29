//! Play-mode backend abstraction owned by the editor session and implemented by
//! the runtime backend.
//!
//! The trait deals only in editor-owned data contracts, so it is object-safe
//! and adds no engine-package dependency to the editor session aggregate.

use std::path::PathBuf;

use acacia_asset::RuntimeRole;
#[cfg(test)]
use acacia_node::{NodeData, NodeFile};
use serde::{Deserialize, Serialize};
#[cfg(test)]
use std::path::Path;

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
mod backend;
mod input;
mod input_diff;
pub use backend::PlayModeBackend;

// What a game is started with, and the values it publishes for the games that
// start after it.
mod launch;

// Whether the game takes text travels like its cursor, and the Game View
// opens the editor window's input method for it.
mod text_input;

// The running world travels to the editor as what changed since the editor
// last heard, and only while one of its panels shows it.
mod world_diff;

// A navmesh bake's parameters and report, free of any navigation dependency.
mod nav_bake;

pub use cursor::PlayCursor;
pub use frame_descriptor::FrameDescriptor;
pub use frame_handles::SharedFrameSlots;
pub use input::{
    PlayComposition, PlayGamepadValue, PlayInput, PlayInputAction, PlayInputActionKey, PlayInputContext,
    PlayInputDevice, PlayInputHandler, PlayInputScheme, PlayInputState, PlayInputTraceEntry, PlayInputUser,
};
pub use input_diff::{PlayInputDiff, PlayInputMirror, PlayInputQuery, PlayInputTracker};
pub use launch::{PlayLaunchValue, PlaySessionStart};
pub use nav_bake::{NavBakeParams, NavBakeReport};
pub use play_child::{PlayChild, bake_nav_mesh_in_new_child};
pub use text_input::PlayTextInput;
pub use world_diff::{PlayWorldDiff, PlayWorldMirror, PlayWorldQuery, PlayWorldTracker, PlayWorldView};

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
    #[serde(default)]
    pub frame: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub stack_trace: Option<String>,
}

impl PlayLog {
    pub fn new(level: PlayLogLevel, message: impl Into<String>, source: impl Into<String>) -> Self {
        Self {
            level,
            message: message.into(),
            source: source.into(),
            frame: 0,
            stack_trace: None,
        }
    }

    pub fn with_frame(mut self, frame: u64) -> Self {
        self.frame = frame;
        self
    }

    pub fn with_stack_trace(mut self, stack_trace: Option<String>) -> Self {
        self.stack_trace = stack_trace.filter(|trace| !trace.is_empty());
        self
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
    /// The imported assets this call's frames failed to decode, each object
    /// once a session, for the editor to import again from source.
    pub failed_loads: Vec<PlayFailedLoad>,
    /// The launch values the game published during this call, in order, each
    /// reported once.
    pub published_values: Vec<PlayLaunchValue>,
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
    pub world: Option<Result<PlayWorldDiff, PlayError>>,
    /// The camera the game draws with, described for the Game View, when it
    /// changed since the last poll.
    pub camera_status: Option<String>,
    /// The cursor the game asks its window for, when it changed since the
    /// last poll.
    pub cursor: Option<PlayCursor>,
    /// The text input the game asks its window for, when it changed since
    /// the last poll.
    pub text_input: Option<PlayTextInput>,
    /// The imported assets the game failed to decode since the last poll,
    /// each object once a session, for the editor to import again from
    /// source.
    pub failed_loads: Vec<PlayFailedLoad>,
    /// The launch values the game published since the last poll, in order,
    /// each reported once.
    pub published_values: Vec<PlayLaunchValue>,
}

/// An imported asset a play session read from the project's import and
/// failed to decode. The editor asks its import service to import the asset
/// again from source, which a stale import cache needs.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
pub struct PlayFailedLoad {
    pub asset_id: acacia_core::AssetId,
    /// The SHA-256 of the imported object the session read, in hex.
    pub object_sha256: String,
    pub message: String,
}

#[derive(Clone, Debug, PartialEq, Deserialize, Serialize)]
pub struct PlayUICanvasSnapshot {
    pub node_id: uuid::Uuid,
    /// Opaque presentation bytes, validated and restored by the UI package.
    pub presentation: Vec<u8>,
}

use acacia_scripting_core::ScriptReloadMode;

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
    /// The imported assets the frame's world failed to decode, for the
    /// editor to import them again from source.
    pub failed_loads: Vec<PlayFailedLoad>,
}

/// Non-blank flag + mean luminance (`0.0..=1.0`) of a tightly packed RGBA8 buffer.
pub fn summarize_rgba8(pixels: &[u8]) -> (bool, f32) {
    if pixels.len() < 4 {
        return (false, 0.0);
    }
    let first = &pixels[0..3];
    let mut non_blank = false;
    let mut luma_sum = 0.0f64;
    let mut count = 0u64;
    for px in pixels.as_chunks::<4>().0 {
        if &px[0..3] != first {
            non_blank = true;
        }
        luma_sum += 0.2126 * px[0] as f64 + 0.7152 * px[1] as f64 + 0.0722 * px[2] as f64;
        count += 1;
    }
    let mean = if count > 0 {
        (luma_sum / count as f64) / 255.0
    } else {
        0.0
    };
    (non_blank, mean as f32)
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
#[derive(Clone, Debug, thiserror::Error, Deserialize, Serialize)]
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
    /// a host needs -- which plugin, for which role, which artifact was missing,
    /// which crate builds it -- and it is serialized like every other variant,
    /// so it survives the play child's wire unchanged.
    #[error(
        "native plugin '{plugin}' has no compiled dylib at {}; build it with `cargo build` in {} before entering play",
        .dylib.display(),
        .crate_dir.display()
    )]
    NativePluginNotBuilt {
        plugin: String,
        role: RuntimeRole,
        dylib: PathBuf,
        crate_dir: PathBuf,
    },
    #[error("project Play image requires a build in {}: {reason}", .project_root.display())]
    NativeScriptsNotBuilt {
        project_root: PathBuf,
        /// The role whose program is missing or stale.
        role: RuntimeRole,
        reason: String,
    },
    /// The world holds C# scripts, and no build of them for the game's role is
    /// there. A host recovers by building the scripts of that role.
    #[error(
        "world contains authored scripts but compiled scripts are not available for the {} at {}; \
         run Build Scripts before entering play",
        .role.as_str(),
        .scripts_dir.display()
    )]
    ScriptsNotBuilt {
        role: RuntimeRole,
        /// Where a build of them would be.
        scripts_dir: PathBuf,
    },
    /// The program that answered `enter` plays the other role.
    #[error("the game to start is a {}, and the Play program is a {}'s", .game.as_str(), .program.as_str())]
    WrongRole { game: RuntimeRole, program: RuntimeRole },
    /// The session cannot use the GPU textures a ring's slots live in: the
    /// processes run on different adapters, or a driver refused the memory.
    /// A host shows the session's frames through a ring in memory instead.
    #[error("the play session cannot share frame textures: {0}")]
    FramesNotShared(String),
    /// An imported asset the session needed does not decode, as when an
    /// older engine wrote it under the same import action. It names the
    /// object it read, for the host to import it again from source.
    #[error("{message}")]
    Undecodable { message: String, load: PlayFailedLoad },
    #[error("{0}")]
    Backend(String),
}

impl PlayError {
    pub fn backend(message: impl Into<String>) -> Self {
        PlayError::Backend(message.into())
    }
}
