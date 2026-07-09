use acacia_app::App;
use acacia_core::Entity;
use uuid::Uuid;

#[cfg(feature = "editor-package-acacia-input")]
use super::input;

/// One active play session: the live world plus the identity needed to read it
/// back into a node file.
pub(super) struct PlaySession {
    pub(super) app: App,
    pub(super) node_id: Uuid,
    pub(super) node_name: String,
    pub(super) entities: Vec<Entity>,
    #[cfg(feature = "editor-package-acacia-input")]
    pub(super) pending_input: input::PendingPlayInput,
    /// Frames advanced since `enter`, monotonic.
    pub(super) frame: u64,
    /// `Some` when C# scripts are running; tracks the last drained console id.
    pub(super) scripting: Option<ScriptingState>,
}

/// Per-session managed-scripting state.
pub(super) struct ScriptingState {
    /// Highest `LogStore` entry id already forwarded to the editor console, so
    /// each `step` only emits newly produced log lines.
    pub(super) last_log_id: u64,
}
