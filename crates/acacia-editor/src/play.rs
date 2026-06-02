//! Play-mode backend abstraction.
//!
//! The editor host is intentionally dependency-light: it knows how to author
//! scenes but not how to *run* the engine. A [`PlayModeBackend`] lets a heavier
//! crate (`acacia-editor-runtime`) own a live `acacia::App` and drive a headless
//! play session, while the host stays free of engine/runtime/CoreCLR deps. The
//! CLI installs a concrete backend via
//! [`crate::host::EditorHost::set_play_backend`].
//!
//! The trait deals only in types the authoring host already understands
//! ([`NodeFile`], paths, plain strings), so it is object-safe and adds no engine
//! dependency to `acacia-editor`.

use std::path::Path;

use acacia_node::NodeFile;

/// Severity of a [`PlayLog`] line surfaced to the editor console.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PlayLogLevel {
    Info,
    Warn,
    Error,
}

/// A log line emitted by the running play session.
#[derive(Clone, Debug)]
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

/// Result of entering play or advancing frames.
#[derive(Clone, Debug, Default)]
pub struct PlayStepResult {
    /// Total frames advanced since `enter` (monotonic across `step` calls).
    pub frame: u64,
    /// Logs produced during this call, in order.
    pub logs: Vec<PlayLog>,
}

/// Result of rendering a scene to an image file. Lets a headless agent confirm
/// a frame was actually produced (and roughly what is in it) without a display.
#[derive(Clone, Debug)]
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

/// Failure modes a [`PlayModeBackend`] can report to the host.
#[derive(Debug, thiserror::Error)]
pub enum PlayError {
    #[error("no play session is active")]
    NotActive,
    #[error("a play session is already active")]
    AlreadyActive,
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
    /// Begin play on `scene`, loading it into a fresh live world rooted at
    /// `project_root` (used to resolve assets/scripts) and running entry
    /// lifecycle. Returns initial logs. Errors if a session is already active.
    fn enter(&mut self, scene: &NodeFile, project_root: &Path)
        -> Result<PlayStepResult, PlayError>;

    /// Advance `frames` deterministic fixed-step frames. Errors if not active.
    fn step(&mut self, frames: u32) -> Result<PlayStepResult, PlayError>;

    /// Stop the session and tear down the live world. No-op if not active.
    fn exit(&mut self) -> Result<(), PlayError>;

    /// Serialize the current live world back to a [`NodeFile`] so an agent can
    /// read component values the simulation produced. Errors if not active.
    fn snapshot(&self) -> Result<NodeFile, PlayError>;

    /// Deliver `value` into a live script's public string `field` so the running
    /// script reads it on the next [`step`](Self::step). This is the headless
    /// "input" channel for turn-based / command-driven games (e.g. feeding a
    /// chess move): there is no keyboard, so an agent injects commands instead.
    ///
    /// `script` is the script class name as it appears in the scene `scripts`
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

    /// Render `scene` to an image file at `output` (a headless "screenshot") so
    /// an agent can *see* what it is building, not just read state back. Renders
    /// offscreen — no window required. `project_root` resolves any scene assets.
    ///
    /// The default implementation reports that rendering is unsupported, so
    /// non-rendering backends and test doubles need not implement it.
    fn render_frame(
        &mut self,
        scene: &NodeFile,
        project_root: &Path,
        width: u32,
        height: u32,
        output: &Path,
    ) -> Result<RenderedFrame, PlayError> {
        let _ = (scene, project_root, width, height, output);
        Err(PlayError::backend(
            "this play backend does not support headless rendering",
        ))
    }

    /// Whether a play session is currently active.
    fn is_active(&self) -> bool;
}
