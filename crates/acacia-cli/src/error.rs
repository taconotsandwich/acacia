use crate::manifest::ManifestError;

#[derive(Debug, thiserror::Error)]
pub enum CliError {
    #[error(transparent)]
    Build(#[from] acacia_build::BuildError),

    #[error(transparent)]
    Run(#[from] acacia_run::RunError),

    #[error(transparent)]
    Editor(#[from] acacia_editor_cli::EditorCliError),

    #[error(transparent)]
    ImportCli(#[from] acacia_import_cli::ImportCliError),

    #[error(transparent)]
    Manifest(#[from] ManifestError),

    #[error(transparent)]
    Node(#[from] acacia_node::NodeError),

    #[error(transparent)]
    Import(#[from] acacia_asset::AssetRegistryError),

    #[error(transparent)]
    Asset(#[from] acacia_loader::AssetError),

    #[error(transparent)]
    NativeAot(#[from] acacia_scripting_build::NativeAotError),

    #[error(transparent)]
    Io(#[from] std::io::Error),

    #[error("{0}")]
    Other(String),
}
