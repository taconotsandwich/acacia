use acacia_project::manifest::ManifestError;
use acacia_project::play_plan::PlayPlanError;

use crate::play::PlayError;
use crate::project::EditorProjectError;
use crate::state::EditorStateError;

use super::PlayAwaitedValue;
use super::waiting::LONGEST_WAIT;

/// What the Game View and a frame asked of a game without a window say.
pub(super) const NO_PICTURE: &str = "This game has no picture.";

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

/// Why Play does not list, choose or start a plan.
#[derive(Debug, thiserror::Error)]
pub enum SessionPlanError {
    #[error("The project's plans cannot be read: {0}")]
    Manifest(#[source] Box<ManifestError>),
    #[error("Play has no plan '{plan}'; its plans are: {}", plans.join(", "))]
    UnknownPlan { plan: String, plans: Vec<String> },
    #[error("Plan '{plan}' is no preset, so it takes no number of servers, clients or bots.")]
    TakesNoCounts { plan: String },
    #[error("Plan '{plan}' starts at most {limit} {kind}, not {count}.")]
    AboveLimit {
        plan: String,
        kind: &'static str,
        count: u16,
        limit: u16,
    },
    #[error("Plan '{plan}' cannot be made: {source}")]
    Preset {
        plan: String,
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },
    #[error("Plan '{plan}': {source}")]
    Unresolved {
        plan: String,
        #[source]
        source: PlayPlanError,
    },
    #[error("Plan '{plan}': instance '{instance}' runs on the web; run it with acacia run --plan {plan}")]
    WebInstance { plan: String, instance: String },
    #[error(
        "Plan '{plan}': instance '{instance}' refers to '{{session:{key}}}', which Play has no value for; \
         run it with acacia run --plan {plan}"
    )]
    SessionValue {
        plan: String,
        instance: String,
        key: String,
    },
    #[error(
        "Plan '{plan}': instance '{instance}' sets the launch value 'world.startup', which Play does not read; \
         name its world with `world`"
    )]
    WorldLaunchValue { plan: String, instance: String },
    #[error("Plan '{plan}': instance '{instance}' cannot start in '{world}': {source}")]
    World {
        plan: String,
        instance: String,
        world: String,
        #[source]
        source: Box<EditorProjectError>,
    },
    #[error("No world document is loaded to play.")]
    NoOpenWorld,
    #[error("Failed to serialize world document for play: {0}")]
    SerializeOpenWorld(#[source] Box<EditorStateError>),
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
    #[error("Play has no running game '{game}'; the games that run are: {}", running.join(", "))]
    NoRunningGame { game: String, running: Vec<String> },
    /// Some of the games of Play failed. The others did what was asked.
    #[error("{}", .0.iter().map(ToString::to_string).collect::<Vec<_>>().join("; "))]
    InstancesFailed(Vec<PlayInstanceError>),
    /// A game that waited for a value refused to start once it was there.
    #[error("Start failed: {0}")]
    StartFailed(#[source] Box<PlayError>),
    #[error(
        "Start failed: waits for '{}' of '{}', which ended before it published it",
        .0.key,
        .0.instance
    )]
    AwaitedGameEnded(PlayAwaitedValue),
    #[error(
        "Start failed: waits for '{}' of '{}', which did not publish it within {} seconds",
        .0.key,
        .0.instance,
        LONGEST_WAIT.as_secs()
    )]
    AwaitedValueLate(PlayAwaitedValue),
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
    SerializeWorldForRender(#[source] Box<EditorStateError>),
    /// A server, or a client that runs headless, is asked for a frame.
    #[error("{}", NO_PICTURE)]
    GameHasNoPicture,
    #[error("A server takes no input.")]
    ServerTakesNoInput,
    #[error("Render failed: {0}")]
    RenderFailed(#[source] Box<PlayError>),
    #[error("Navmesh bake failed: {0}")]
    NavMeshBakeFailed(#[source] Box<PlayError>),
    #[error("A server bakes no navmesh, and this play backend runs one game only.")]
    ServerBakesNoNavMesh,
    #[error("Live edit skipped: {0}")]
    LiveEditNodeLookup(#[source] Box<EditorStateError>),
    #[error("Live edit skipped: {0}")]
    LiveEditApplyFailed(#[source] Box<PlayError>),
    #[error("The running game did not take the new imports: {0}")]
    RefreshImportsFailed(#[source] Box<PlayError>),
    #[error("{0}")]
    Backend(#[source] Box<PlayError>),
}
