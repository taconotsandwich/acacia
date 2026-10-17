use alloc::string::{String, ToString};

/// Errors that can occur during asset loading.
#[derive(Debug, thiserror::Error)]
pub enum AssetError {
    #[cfg(feature = "std")]
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),

    #[error("deserialization error: {0}")]
    Deserialize(String),

    #[error("asset not found: {0}")]
    NotFound(String),

    #[error("no loader registered for type: {0}")]
    NoLoader(String),

    #[error("asset {id} requested as {requested}, but existing/catalog type is {actual}")]
    TypeMismatch {
        id: acacia_core::AssetId,
        requested: String,
        actual: String,
    },

    #[error("provider error: {0}")]
    Provider(String),

    #[error(
        "runtime manifest version {found} is not supported; this engine reads version \
         {expected}, so rebuild the project with it"
    )]
    UnsupportedManifestVersion { found: u32, expected: u32 },
}

impl AssetError {
    #[cfg(feature = "std")]
    pub(crate) fn clone_for_event(&self) -> Self {
        match self {
            AssetError::Io(err) => AssetError::Io(std::io::Error::new(err.kind(), err.to_string())),
            AssetError::Deserialize(msg) => AssetError::Deserialize(msg.clone()),
            AssetError::NotFound(msg) => AssetError::NotFound(msg.clone()),
            AssetError::NoLoader(msg) => AssetError::NoLoader(msg.clone()),
            AssetError::TypeMismatch {
                id,
                requested,
                actual,
            } => AssetError::TypeMismatch {
                id: *id,
                requested: requested.clone(),
                actual: actual.clone(),
            },
            AssetError::Provider(msg) => AssetError::Provider(msg.clone()),
            AssetError::UnsupportedManifestVersion { found, expected } => {
                AssetError::UnsupportedManifestVersion {
                    found: *found,
                    expected: *expected,
                }
            }
        }
    }
}

impl From<acacia_binary::BinaryError> for AssetError {
    fn from(e: acacia_binary::BinaryError) -> Self {
        AssetError::Deserialize(e.to_string())
    }
}
