use crate::play::PlayError;

/// Failure exporting GPU frame slot textures for a play session.
#[derive(Debug, thiserror::Error)]
pub enum FrameSlotExportError {
    #[error("the editor cannot share a frame texture: {0}")]
    ShareTexture(#[source] Box<dyn std::error::Error + Send + Sync>),
    #[error("the device cannot export memory")]
    DeviceCannotExport,
}

/// Failure validating a key name sent to a play session.
#[derive(Debug, thiserror::Error)]
#[error("{source}")]
pub struct PlayKeyError {
    #[source]
    pub source: Box<dyn std::error::Error + Send + Sync>,
}

impl PlayKeyError {
    #[must_use]
    pub fn new(source: impl std::error::Error + Send + Sync + 'static) -> Self {
        Self {
            source: Box::new(source),
        }
    }
}

/// The failure of one game of Play, while Play has more than one.
#[derive(Debug, thiserror::Error)]
#[error("{name}: {source}")]
pub struct PlayInstanceError {
    /// The name of the game that failed.
    pub name: String,
    #[source]
    pub source: SessionPlayError,
}

/// Failure controlling or interacting with a play session from [`EditorSession`](crate::session::EditorSession).
#[derive(Debug, thiserror::Error)]
pub enum SessionPlayError {
    #[error("Cannot replace the play backend while play mode is active.")]
    CannotReplaceActiveBackend,
    #[error("Cannot install an already-active play backend.")]
    AlreadyActiveBackend,
    #[error("No play backend is installed.")]
    NoBackend,
    #[error("no play backend is installed")]
    NoBackendForReload,
    #[error("No active play session.")]
    NoActiveSession,
    #[error("no play session is active")]
    NoActiveSessionForReload,
    #[error("the active play session has no loaded managed scripts")]
    NoLoadedScripts,
    #[error("Play mode can only be paused while it is playing.")]
    CannotPause,
    #[error("Play mode can only resume while it is paused.")]
    CannotResume,
    #[error("Play mode can only step while it is playing or paused.")]
    CannotStep,
    #[error("Play has no running game at index {0}.")]
    NoRunningInstance(usize),
    /// Some of the games of Play failed. The others did what was asked.
    #[error("{}", .0.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))]
    InstancesFailed(Vec<PlayInstanceError>),
    #[error("Pause failed: {0}")]
    PauseFailed(#[source] Box<PlayError>),
    #[error("Resume failed: {0}")]
    ResumeFailed(#[source] Box<PlayError>),
    #[error("Game view update failed: {0}")]
    ViewportUpdateFailed(#[source] Box<PlayError>),
    #[error("Play failed: {0}")]
    StepFailed(#[source] Box<PlayError>),
    #[error("Play world update failed: {0}")]
    WorldUpdateFailed(#[source] Box<PlayError>),
    #[error("Exit play failed: {0}")]
    ExitFailed(#[source] Box<PlayError>),
    #[error("Play snapshot failed: {0}")]
    SnapshotFailed(#[source] Box<PlayError>),
    #[error("Game view input state failed: {0}")]
    InputStateFailed(#[source] Box<PlayError>),
    #[error("Send command failed: {0}")]
    SendCommandFailed(#[source] Box<PlayError>),
    #[error("Send input failed: {0}")]
    SendInputFailed(#[source] Box<PlayError>),
    #[error("{0}")]
    InvalidKey(#[from] PlayKeyError),
    #[error("Failed to serialize world document for render: {0}")]
    SerializeWorldForRender(#[source] Box<crate::state::EditorStateError>),
    #[error("Render failed: {0}")]
    RenderFailed(#[source] Box<PlayError>),
    #[error("Navmesh bake failed: {0}")]
    NavMeshBakeFailed(#[source] Box<PlayError>),
    #[error("Live edit skipped: {0}")]
    LiveEditNodeLookup(#[source] Box<crate::state::EditorStateError>),
    #[error("Live edit skipped: {0}")]
    LiveEditApplyFailed(#[source] Box<PlayError>),
    #[error("The running game did not take the new imports: {0}")]
    RefreshImportsFailed(#[source] Box<PlayError>),
    #[error("{0}")]
    Backend(#[source] Box<PlayError>),
}
