#[cfg(any(feature = "authoring", test))]
use alloc::boxed::Box;
use alloc::string::String;

#[cfg(feature = "std")]
use std::path::PathBuf;

#[derive(Debug, thiserror::Error)]
pub enum AssetRegistryError {
    #[cfg(feature = "std")]
    #[error("I/O error: {0}")]
    IO(#[from] std::io::Error),
    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    #[error("TOML parse error: {0}")]
    Toml(#[source] Box<dyn core::error::Error + Send + Sync>),
    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    #[error("TOML serialize error: {0}")]
    TomlSer(#[source] Box<dyn core::error::Error + Send + Sync>),
    #[error("asset not found: {0}")]
    NotFound(String),
    #[error("duplicate asset ID: {0}")]
    Duplicate(String),
    #[error("invalid asset key: {0}")]
    InvalidAssetKey(String),
    #[error("import error: {0}")]
    Import(String),
    /// An importer refused one field of its source, named by its path in the
    /// source document, such as `frames[2].sprite`.
    #[error("import error: {field}: {message}")]
    ImportField { field: String, message: String },
    #[cfg(feature = "std")]
    #[error("import source path `{source_path}` is not normalized within asset root `{asset_root}`")]
    InvalidImportSourcePath { source_path: PathBuf, asset_root: PathBuf },
    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    #[error("failed to resolve project root {project_root} for import writer lease: {source}")]
    ImportWriterLeaseResolve {
        project_root: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    #[error("failed to open project import writer lease at {path}: {source}")]
    ImportWriterLeaseOpen {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    #[error("failed to acquire project import writer lease at {path}: {source}")]
    ImportWriterLeaseAcquire {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    #[error("failed to open project import write fence at {path}: {source}")]
    ImportWriteFenceOpen {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    #[error("failed to acquire project import write fence at {path}: {source}")]
    ImportWriteFenceAcquire {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    #[error("project import writes are blocked by an active project fence at {path}")]
    ImportWriteFenceBusy { path: PathBuf },
    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    #[error("project import recovery remains pending at {path}")]
    ImportRecoveryPending { path: PathBuf },
    /// The owned path and strings are boxed slices so the variant stays inside
    /// the `result_large_err` budget every fallible function in this crate
    /// pays, on Windows too, where a `PathBuf` is a word wider than elsewhere.
    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    #[error(
        "project import object {object_path} is unusable during {stage}: {cause}; \
         it is named by the {target_role} manifest for target {target_key}, \
         source {source_key}, digest {object_sha256}"
    )]
    ManifestOutputRejected {
        object_path: Box<std::path::Path>,
        stage: &'static str,
        target_role: &'static str,
        target_key: Box<str>,
        source_key: Box<str>,
        object_sha256: Box<str>,
        /// Interpolated into the message as well as carried here: the import
        /// pipeline renders failures with `error.to_string()`, so a cause left
        /// to the source chain alone never reaches the user.
        #[source]
        cause: Box<AssetRegistryError>,
    },
    #[error("{kind}: unsupported version {version}; expected {expected}")]
    UnsupportedSchema {
        kind: &'static str,
        version: u32,
        expected: u32,
    },
}

impl AssetRegistryError {
    /// The source field an importer refused, when it named one.
    pub fn import_field(&self) -> Option<&str> {
        match self {
            Self::ImportField { field, .. } => Some(field),
            _ => None,
        }
    }

    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    pub(crate) fn from_toml_de(error: toml::de::Error) -> Self {
        Self::Toml(Box::new(error))
    }

    #[cfg(any(feature = "authoring", all(test, feature = "std")))]
    pub(crate) fn from_toml_ser(error: toml::ser::Error) -> Self {
        Self::TomlSer(Box::new(error))
    }
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
impl From<crate::importer_settings::ImporterSettingsError> for AssetRegistryError {
    fn from(error: crate::importer_settings::ImporterSettingsError) -> Self {
        Self::Import(error.to_string())
    }
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
impl From<crate::import_action::ImportAnalysisError> for AssetRegistryError {
    fn from(error: crate::import_action::ImportAnalysisError) -> Self {
        Self::Import(error.to_string())
    }
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
impl From<crate::import_action::ImportAnalyzeRequestError> for AssetRegistryError {
    fn from(error: crate::import_action::ImportAnalyzeRequestError) -> Self {
        Self::Import(error.to_string())
    }
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
impl From<crate::import_action::ImportExecuteRequestError> for AssetRegistryError {
    fn from(error: crate::import_action::ImportExecuteRequestError) -> Self {
        Self::Import(error.to_string())
    }
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
impl From<crate::import_action::ImportActionIdentityError> for AssetRegistryError {
    fn from(error: crate::import_action::ImportActionIdentityError) -> Self {
        Self::Import(error.to_string())
    }
}
