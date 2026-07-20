use crate::manifest::ManifestError;

#[derive(Debug, thiserror::Error)]
pub enum CliError {
    #[cfg(feature = "build")]
    #[error(transparent)]
    Build(Box<acacia_build::BuildError>),

    #[cfg(feature = "run")]
    #[error(transparent)]
    Run(Box<acacia_run::RunError>),

    #[cfg(feature = "editor")]
    #[error(transparent)]
    Editor(#[from] acacia_editor_cli::EditorCliError),

    #[cfg(feature = "import")]
    #[error(transparent)]
    ImportCli(#[from] acacia_import_cli::ImportCliError),

    #[error(transparent)]
    Manifest(#[from] ManifestError),

    #[error(transparent)]
    Node(#[from] acacia_node::NodeError),

    #[error(transparent)]
    Io(#[from] std::io::Error),

    #[error("{0}")]
    Other(String),
}

#[cfg(feature = "build")]
impl From<acacia_build::BuildError> for CliError {
    fn from(error: acacia_build::BuildError) -> Self {
        Self::Build(Box::new(error))
    }
}

#[cfg(feature = "run")]
impl From<acacia_run::RunError> for CliError {
    fn from(error: acacia_run::RunError) -> Self {
        Self::Run(Box::new(error))
    }
}
