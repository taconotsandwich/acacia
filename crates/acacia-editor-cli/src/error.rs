#[derive(Debug, thiserror::Error)]
pub enum EditorCliError {
    #[error(transparent)]
    Manifest(#[from] acacia_project::manifest::ManifestError),

    #[error(transparent)]
    Io(#[from] std::io::Error),

    #[error(transparent)]
    Play(#[from] acacia_editor::session::SessionPlayError),

    #[error(transparent)]
    Replay(#[from] acacia_editor::protocol::SessionReplayError),

    #[error(transparent)]
    Extensions(#[from] acacia_editor_host::editor_services::ExtensionServiceError),

    #[error("{0}")]
    Other(String),
}
