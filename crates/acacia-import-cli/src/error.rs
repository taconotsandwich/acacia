#[derive(Debug, thiserror::Error)]
pub enum ImportCliError {
    #[error(transparent)]
    Manifest(#[from] acacia_project::manifest::ManifestError),

    #[error(transparent)]
    Import(#[from] acacia_import::ImportFailure),

    #[error(transparent)]
    AssetRegistry(#[from] acacia_asset::AssetRegistryError),

    #[error(transparent)]
    Asset(#[from] acacia_loader::AssetError),

    #[error(transparent)]
    Io(#[from] std::io::Error),

    #[error("{0}")]
    Other(String),
}

#[cfg(test)]
#[path = "tests/error/mod.rs"]
mod tests;
