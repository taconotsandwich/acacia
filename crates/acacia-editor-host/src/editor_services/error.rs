use crate::managed_editor::{
    ExtensionLookupError, ManagedEditorInvokeError, ManagedEditorLoadError, RustEditorCallError,
};

#[derive(Debug, thiserror::Error)]
pub enum EditorServicesInitError {
    #[error(transparent)]
    CurrentExecutable(#[from] std::io::Error),

    #[error(transparent)]
    PlayBackend(#[from] acacia_editor::session::SessionPlayError),
}

#[derive(Debug, thiserror::Error)]
pub enum ExtensionServiceError {
    #[error(transparent)]
    ManagedEditorLoad(#[from] ManagedEditorLoadError),

    #[error(transparent)]
    ExtensionLookup(#[from] ExtensionLookupError),

    #[error(transparent)]
    ManagedEditorInvoke(#[from] ManagedEditorInvokeError),

    #[error(transparent)]
    RustEditorCall(#[from] RustEditorCallError),

    #[error(transparent)]
    Json(#[from] serde_json::Error),

    #[error(transparent)]
    Declarations(#[from] acacia_script_manifest::editor::DeclarationError),

    #[error("Agentic invocations must settle before replacing extensions")]
    AgenticPending,

    #[error("{0}")]
    ComponentEditors(String),

    #[error("Editor command '{id}' is not registered in this session.")]
    CommandNotRegistered { id: String },

    #[error("Editor command '{id}' has Rust metadata but no executable Rust command handler.")]
    MissingRustCommandHandler { id: String },

    #[error("Editor command '{id}' is disabled: its validator says it cannot run now.")]
    CommandDisabled { id: String },

    #[error("Editor overlay '{id}' is not registered in this session.")]
    OverlayNotRegistered { id: String },

    #[error("The overlay choice was not saved: {0}")]
    SaveOverlayChoices(#[source] std::io::Error),

    #[error("Editor window '{id}' has no dock panel.")]
    WindowNoDockPanel { id: String },

    #[error("Editor window '{id}' closed as it opened.")]
    WindowClosedOnOpen { id: String },

    #[error("Editor window '{id}' is not registered in this session.")]
    WindowNotRegistered { id: String },

    #[error("Unknown editor window operation")]
    UnknownWindowOperation,

    #[error("Editor window '{id}' has Rust metadata but no executable Rust window handler.")]
    MissingRustWindowHandler { id: String },

    #[error("Invalid Rust window update result")]
    InvalidRustWindowUpdate,

    #[error("Close prompt for '{id}' does not name its open window instance.")]
    InvalidClosePromptInstance { id: String },

    #[error("Editor window '{id}' is owned by another provider")]
    WindowOwnedByAnotherProvider { id: String },

    #[error("Editor window '{id}' is already owned by another provider.")]
    WindowAlreadyOwned { id: String },

    #[error("Both editor providers opened '{id}'")]
    DuplicateOpenWindow { id: String },

    #[error("{0}")]
    CachedWindowOpen(#[source] std::sync::Arc<ExtensionServiceError>),

    #[error("This editor runs no package editors")]
    NoPackageEditors,

    #[error(transparent)]
    PackageAsset(#[from] acacia_editor_rs::PackageAssetError),

    #[error("The native plugin that added the editor command '{id}' has unloaded.")]
    NativeCommandUnloaded { id: String },

    #[error("The Rust editor tool returned an invalid response")]
    InvalidToolResponse,

    #[error("The Rust editor tool returned an invalid availability")]
    InvalidToolAvailability,

    #[error("The Rust editor tool returned an invalid activation result")]
    InvalidToolActivation,

    #[error("The Rust editor tool drew invalid shapes: {0}")]
    InvalidToolShapes(#[source] serde_json::Error),
}
