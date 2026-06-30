use crate::manifest::ManifestError;

#[derive(Debug, thiserror::Error)]
pub enum CliError {
    #[cfg(feature = "build")]
    #[error(transparent)]
    Build(#[from] acacia_build::BuildError),

    #[cfg(feature = "run")]
    #[error(transparent)]
    Run(#[from] acacia_run::RunError),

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

    #[cfg(feature = "build")]
    #[error(transparent)]
    Asset(#[from] acacia_loader::AssetError),

    #[error(transparent)]
    Io(#[from] std::io::Error),

    #[error("{0}")]
    Other(String),
}
