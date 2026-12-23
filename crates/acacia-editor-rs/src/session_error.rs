use acacia_editor_protocol::JoinedFailuresError;
use acacia_scripting_tools::RouteError;
use acacia_ui_api::UICodecError;

use crate::{EditorContextError, native::SavedWindowError};

/// Why an editor GUI operation was rejected.
#[derive(Debug, thiserror::Error)]
pub enum EditorGuiError {
    #[error("{0}")]
    EditorContext(#[from] EditorContextError),
    #[error("The Rust editor window has retired")]
    WindowRetired,
    #[error("The editor GUI has retired")]
    SurfaceRetired,
    #[error("This GUI belongs to a panel, not a window")]
    NoWindow,
    #[error("Editor UI documents must use a project-relative path or package://<package>/<path>, separated by '/'")]
    InvalidDocumentPath,
    #[error("An action element id must not be empty")]
    EmptyActionElementId,
    #[error("Too many repaint requests")]
    TooManyRepaintRequests,
}

/// Why a package editor asset URI could not be resolved among embedded assets.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PackageAssetError {
    #[error("'{uri}' does not name a package://<package>/<path> asset")]
    InvalidUri { uri: String },
    #[error("No package editor this project runs embeds '{uri}'")]
    NotEmbedded { uri: String },
}

/// Why a linked package editor session operation failed.
#[derive(Debug, thiserror::Error)]
pub enum LinkedEditorError {
    #[error("The linked Rust editor session is already initialized")]
    AlreadyInitialized,
    #[error("No linked Rust editor session is running")]
    NotRunning,
    #[error("{0}")]
    MultiEditCallbackPanicked(String),
    #[error("{0}")]
    EncodeDeclarations(#[source] serde_json::Error),
    #[error("{0}")]
    EditorSession(#[from] EditorSessionError),
}

/// Why an in-process Rust editor plugin session could not execute an operation.
#[derive(Debug, thiserror::Error)]
pub enum EditorSessionError {
    #[error("The Rust editor session has unloaded")]
    SessionUnloaded,
    #[error("Unknown Rust editor operation '{operation}'")]
    UnknownOperation { operation: String },
    #[error("Missing {name}")]
    MissingArgument { name: &'static str },
    #[error("Unknown {name} '{value}'")]
    InvalidArgument { name: &'static str, value: String },
    #[error("{0}")]
    DecodeArguments(#[source] serde_json::Error),
    #[error("{0}")]
    EncodeResponse(#[source] serde_json::Error),
    #[error("{0}")]
    SavedWindow(#[from] SavedWindowError),
    #[error("{0}")]
    Route(#[from] RouteError),
    #[error("Multiple routes declare the same name")]
    DuplicateRouteName,
    #[error("No route named '{name}' is loaded")]
    RouteNotFound { name: String },
    #[error("Multiple routes declare '{name}'")]
    MultipleRoutes { name: String },
    #[error("Invocation '{id}' already exists")]
    InvocationAlreadyExists { id: String },
    #[error("Invocation '{id}' is no longer pending")]
    InvocationNotPending { id: String },
    #[error("No executable Rust {kind} handler for '{id}'")]
    MissingHandler { kind: &'static str, id: String },
    #[error("More than one Rust {kind} handler for '{id}'")]
    DuplicateHandler { kind: &'static str, id: String },
    #[error("Rust {kind} '{id}' is already in a callback")]
    CallbackReentered { kind: &'static str, id: String },
    #[error("The {kind} lifecycle is already running")]
    LifecycleReentered { kind: &'static str },
    #[error("{0}")]
    CallbackPanicked(String),
    #[error("{0}")]
    Callback(#[source] Box<dyn std::error::Error + Send + Sync>),
    #[error("Rust command '{id}' failed: {detail}")]
    CommandCallback { id: String, detail: String },
    #[error("Editor tool '{id}' is not enabled")]
    ToolNotEnabled { id: String },
    #[error("The Rust editor tools have unloaded")]
    ToolsUnloaded,
    #[error("Editor window '{id}' is not open")]
    WindowNotOpen { id: String },
    #[error("Editor window '{id}' allows only one open instance")]
    WindowSingleInstanceOnly { id: String },
    #[error("The Rust window session is retiring")]
    WindowRetiring,
    #[error("The window instance has retired")]
    WindowRetired,
    #[error("Window properties are already borrowed")]
    WindowPropertiesBorrowed,
    #[error("Window sizes cannot be captured because they are invalid")]
    WindowInvalidSizes,
    #[error("Window update time must be finite and nonnegative")]
    WindowInvalidUpdateTime,
    #[error("Invalid window token")]
    WindowInvalidToken,
    #[error("Rust editor window '{id}' failed to open: {source}")]
    WindowOpen {
        id: String,
        #[source]
        source: Box<EditorSessionError>,
    },
    #[error("Inspector section '{id}' must list its node first")]
    InspectorInvalidSection { id: String },
    #[error("Component values must be a JSON object")]
    ComponentValuesNotObject,
    #[error("A validation refusal needs a message")]
    EmptyValidationRefusalMessage,
    #[error("Gizmo target index {index} is out of range")]
    GizmoTargetOutOfRange { index: usize },
    #[error("The graph has no port {port}")]
    GraphPortNotFound { port: String },
    #[error("No graph schema provides the domain '{domain}'")]
    GraphSchemaNotFound { domain: String },
    #[error("No graph live adapter handles the domain '{domain}'")]
    GraphLiveAdapterNotFound { domain: String },
    #[error("No graph node preview provider handles the domain '{domain}'")]
    GraphNodePreviewProviderNotFound { domain: String },
    #[error("{0}")]
    PanelFailures(#[from] JoinedFailuresError),
    #[error("The {kind} has no GUI")]
    PanelNoGui { kind: &'static str },
    #[error("{0}")]
    EditorContext(#[from] EditorContextError),
    #[error("{0}")]
    EditorGui(#[from] EditorGuiError),
    #[error("{0}")]
    UICodec(#[from] UICodecError),
    #[error("Invalid editor GUI instance token")]
    InvalidGuiInstanceToken,
}
