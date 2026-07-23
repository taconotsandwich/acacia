#[derive(Debug, thiserror::Error)]
pub enum AssetRegistryError {
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[cfg(any(feature = "authoring", test))]
    #[error("TOML parse error: {0}")]
    Toml(#[from] toml::de::Error),
    #[cfg(any(feature = "authoring", test))]
    #[error("TOML serialize error: {0}")]
    TomlSer(#[from] toml::ser::Error),
    #[error("asset not found: {0}")]
    NotFound(String),
    #[error("duplicate asset ID: {0}")]
    Duplicate(String),
    #[error("invalid asset key: {0}")]
    InvalidAssetKey(String),
    #[error("import error: {0}")]
    Import(String),
    #[error("unsupported {kind} schema version: {version}; expected {expected}")]
    UnsupportedSchema {
        kind: &'static str,
        version: u32,
        expected: u32,
    },
}

impl From<crate::importer_settings::ImporterSettingsError> for AssetRegistryError {
    fn from(error: crate::importer_settings::ImporterSettingsError) -> Self {
        Self::Import(error.to_string())
    }
}
