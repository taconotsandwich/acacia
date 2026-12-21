use std::fmt;

use acacia_editor_protocol::JoinedFailuresError;
use acacia_scripting_tools::AgenticError;
use acacia_ui_api::UICodecError;

use crate::{EditorContextError, native::SavedWindowError};

/// Why an editor GUI operation was rejected.
#[derive(Debug)]
pub enum EditorGuiError {
    EditorContext(EditorContextError),
    WindowRetired,
    SurfaceRetired,
    InvalidDocumentPath,
    EmptyActionElementId,
    TooManyRepaintRequests,
}

impl fmt::Display for EditorGuiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EditorContext(error) => fmt::Display::fmt(error, f),
            Self::WindowRetired => f.write_str("The Rust editor window has retired"),
            Self::SurfaceRetired => f.write_str("The editor GUI has retired"),
            Self::InvalidDocumentPath => f.write_str(
                "Editor UI documents must use a project-relative path or package://<package>/<path>, separated by '/'",
            ),
            Self::EmptyActionElementId => f.write_str("An action element id must not be empty"),
            Self::TooManyRepaintRequests => f.write_str("Too many repaint requests"),
        }
    }
}

impl std::error::Error for EditorGuiError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::EditorContext(error) => Some(error),
            Self::WindowRetired
            | Self::SurfaceRetired
            | Self::InvalidDocumentPath
            | Self::EmptyActionElementId
            | Self::TooManyRepaintRequests => None,
        }
    }
}

impl From<EditorContextError> for EditorGuiError {
    fn from(error: EditorContextError) -> Self {
        Self::EditorContext(error)
    }
}

/// Why a package editor asset URI could not be resolved among embedded assets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PackageAssetError {
    InvalidUri { uri: String },
    NotEmbedded { uri: String },
}

impl fmt::Display for PackageAssetError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidUri { uri } => {
                write!(f, "'{uri}' does not name a package://<package>/<path> asset")
            }
            Self::NotEmbedded { uri } => {
                write!(f, "No package editor this project runs embeds '{uri}'")
            }
        }
    }
}

impl std::error::Error for PackageAssetError {}

/// Why a linked package editor session operation failed.
#[derive(Debug)]
pub enum LinkedEditorError {
    AlreadyInitialized,
    NotRunning,
    MultiEditCallbackPanicked(String),
    EncodeDeclarations(serde_json::Error),
    EditorSession(EditorSessionError),
}

impl fmt::Display for LinkedEditorError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AlreadyInitialized => f.write_str("The linked Rust editor session is already initialized"),
            Self::NotRunning => f.write_str("No linked Rust editor session is running"),
            Self::MultiEditCallbackPanicked(panic) => f.write_str(panic),
            Self::EncodeDeclarations(error) => fmt::Display::fmt(error, f),
            Self::EditorSession(error) => fmt::Display::fmt(error, f),
        }
    }
}

impl std::error::Error for LinkedEditorError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::EncodeDeclarations(error) => Some(error),
            Self::EditorSession(error) => Some(error),
            Self::AlreadyInitialized | Self::NotRunning | Self::MultiEditCallbackPanicked(_) => None,
        }
    }
}

impl From<EditorSessionError> for LinkedEditorError {
    fn from(error: EditorSessionError) -> Self {
        Self::EditorSession(error)
    }
}

/// Why an in-process Rust editor plugin session could not execute an operation.
#[derive(Debug)]
pub enum EditorSessionError {
    SessionUnloaded,
    UnknownOperation {
        operation: String,
    },
    MissingArgument {
        name: &'static str,
    },
    InvalidArgument {
        name: &'static str,
        value: String,
    },
    DecodeArguments(serde_json::Error),
    EncodeResponse(serde_json::Error),
    SavedWindow(SavedWindowError),
    Agentic(AgenticError),
    DuplicateAgenticToolName,
    AgenticToolNotFound {
        name: String,
    },
    MultipleAgenticTools {
        name: String,
    },
    InvocationAlreadyExists {
        id: String,
    },
    InvocationNotPending {
        id: String,
    },
    MissingHandler {
        kind: &'static str,
        id: String,
    },
    DuplicateHandler {
        kind: &'static str,
        id: String,
    },
    CallbackReentered {
        kind: &'static str,
        id: String,
    },
    LifecycleReentered {
        kind: &'static str,
    },
    CallbackPanicked(String),
    Callback(Box<dyn std::error::Error + Send + Sync>),
    CommandCallback {
        id: String,
        detail: String,
    },
    ToolNotEnabled {
        id: String,
    },
    ToolsUnloaded,
    WindowNotOpen {
        id: String,
    },
    WindowSingleInstanceOnly {
        id: String,
    },
    WindowRetiring,
    WindowRetired,
    WindowPropertiesBorrowed,
    WindowInvalidSizes,
    WindowInvalidUpdateTime,
    WindowInvalidToken,
    WindowOpen {
        id: String,
        source: Box<EditorSessionError>,
    },
    InspectorInvalidSection {
        id: String,
    },
    ComponentValuesNotObject,
    EmptyValidationRefusalMessage,
    GizmoTargetOutOfRange {
        index: usize,
    },
    GraphPortNotFound {
        port: String,
    },
    GraphSchemaNotFound {
        domain: String,
    },
    GraphLiveAdapterNotFound {
        domain: String,
    },
    GraphNodePreviewProviderNotFound {
        domain: String,
    },
    PanelFailures(JoinedFailuresError),
    PanelNoGui {
        kind: &'static str,
    },
    EditorContext(EditorContextError),
    EditorGui(EditorGuiError),
    UICodec(UICodecError),
    InvalidGuiInstanceToken,
}

impl fmt::Display for EditorSessionError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SessionUnloaded => f.write_str("The Rust editor session has unloaded"),
            Self::UnknownOperation { operation } => write!(f, "Unknown Rust editor operation '{operation}'"),
            Self::MissingArgument { name } => write!(f, "Missing {name}"),
            Self::InvalidArgument { name, value } => write!(f, "Unknown {name} '{value}'"),
            Self::DecodeArguments(error) | Self::EncodeResponse(error) => fmt::Display::fmt(error, f),
            Self::SavedWindow(error) => fmt::Display::fmt(error, f),
            Self::Agentic(error) => fmt::Display::fmt(error, f),
            Self::DuplicateAgenticToolName => f.write_str("Multiple agentic tools declare the same name"),
            Self::AgenticToolNotFound { name } => write!(f, "No tool named '{name}' is loaded"),
            Self::MultipleAgenticTools { name } => write!(f, "Multiple tools declare '{name}'"),
            Self::InvocationAlreadyExists { id } => write!(f, "Invocation '{id}' already exists"),
            Self::InvocationNotPending { id } => write!(f, "Invocation '{id}' is no longer pending"),
            Self::MissingHandler { kind, id } => write!(f, "No executable Rust {kind} handler for '{id}'"),
            Self::DuplicateHandler { kind, id } => write!(f, "More than one Rust {kind} handler for '{id}'"),
            Self::CallbackReentered { kind, id } => write!(f, "Rust {kind} '{id}' is already in a callback"),
            Self::LifecycleReentered { kind } => write!(f, "The {kind} lifecycle is already running"),
            Self::CallbackPanicked(panic) => f.write_str(panic),
            Self::Callback(error) => fmt::Display::fmt(error, f),
            Self::CommandCallback { id, detail } => write!(f, "Rust command '{id}' failed: {detail}"),
            Self::ToolNotEnabled { id } => write!(f, "Editor tool '{id}' is not enabled"),
            Self::ToolsUnloaded => f.write_str("The Rust editor tools have unloaded"),
            Self::WindowNotOpen { id } => write!(f, "Editor window '{id}' is not open"),
            Self::WindowSingleInstanceOnly { id } => {
                write!(f, "Editor window '{id}' allows only one open instance")
            }
            Self::WindowRetiring => f.write_str("The Rust window session is retiring"),
            Self::WindowRetired => f.write_str("The window instance has retired"),
            Self::WindowPropertiesBorrowed => f.write_str("Window properties are already borrowed"),
            Self::WindowInvalidSizes => f.write_str("Window sizes cannot be captured because they are invalid"),
            Self::WindowInvalidUpdateTime => f.write_str("Window update time must be finite and nonnegative"),
            Self::WindowInvalidToken => f.write_str("Invalid window token"),
            Self::WindowOpen { id, source } => {
                write!(f, "Rust editor window '{id}' failed to open: {source}")
            }
            Self::InspectorInvalidSection { id } => {
                write!(f, "Inspector section '{id}' must list its node first")
            }
            Self::ComponentValuesNotObject => f.write_str("Component values must be a JSON object"),
            Self::EmptyValidationRefusalMessage => f.write_str("A validation refusal needs a message"),
            Self::GizmoTargetOutOfRange { index } => write!(f, "Gizmo target index {index} is out of range"),
            Self::GraphPortNotFound { port } => write!(f, "The graph has no port {port}"),
            Self::GraphSchemaNotFound { domain } => {
                write!(f, "No graph schema provides the domain '{domain}'")
            }
            Self::GraphLiveAdapterNotFound { domain } => {
                write!(f, "No graph live adapter handles the domain '{domain}'")
            }
            Self::GraphNodePreviewProviderNotFound { domain } => {
                write!(f, "No graph node preview provider handles the domain '{domain}'")
            }
            Self::PanelFailures(error) => fmt::Display::fmt(error, f),
            Self::PanelNoGui { kind } => write!(f, "The {kind} has no GUI"),
            Self::EditorContext(error) => fmt::Display::fmt(error, f),
            Self::EditorGui(error) => fmt::Display::fmt(error, f),
            Self::UICodec(error) => fmt::Display::fmt(error, f),
            Self::InvalidGuiInstanceToken => f.write_str("Invalid editor GUI instance token"),
        }
    }
}

impl std::error::Error for EditorSessionError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::DecodeArguments(error) | Self::EncodeResponse(error) => Some(error),
            Self::SavedWindow(error) => Some(error),
            Self::Agentic(error) => Some(error),
            Self::Callback(error) => Some(error.as_ref()),
            Self::WindowOpen { source, .. } => Some(source.as_ref()),
            Self::PanelFailures(error) => Some(error),
            Self::EditorContext(error) => Some(error),
            Self::EditorGui(error) => Some(error),
            Self::UICodec(error) => Some(error),
            _ => None,
        }
    }
}

impl From<SavedWindowError> for EditorSessionError {
    fn from(error: SavedWindowError) -> Self {
        Self::SavedWindow(error)
    }
}

impl From<AgenticError> for EditorSessionError {
    fn from(error: AgenticError) -> Self {
        Self::Agentic(error)
    }
}

impl From<JoinedFailuresError> for EditorSessionError {
    fn from(error: JoinedFailuresError) -> Self {
        Self::PanelFailures(error)
    }
}

impl From<EditorContextError> for EditorSessionError {
    fn from(error: EditorContextError) -> Self {
        Self::EditorContext(error)
    }
}

impl From<EditorGuiError> for EditorSessionError {
    fn from(error: EditorGuiError) -> Self {
        Self::EditorGui(error)
    }
}

impl From<UICodecError> for EditorSessionError {
    fn from(error: UICodecError) -> Self {
        Self::UICodec(error)
    }
}
