use acacia_core::AssetId;

/// Why an asset operation could not be carried out.
///
/// The operations return this instead of writing a code and a message into the
/// managed error buffer: a caller that is not the C ABI - a Rust script, a
/// test, an engine system - gets the failure as a value and decides what to do
/// with it. The C entry points turn it back into the status code and error
/// string managed code expects.
#[derive(Debug)]
pub enum AssetOpError {
    /// The world has no `AssetServer` resource.
    NoAssetServer,
    /// No live asset handle stands for this id.
    InvalidHandle,
    /// Neither the asset table nor the group table knows this id.
    InvalidAssetOrGroupHandle,
    /// No live group handle stands for this id.
    InvalidGroupHandle,
    /// The handle was already released, or its reference count would overflow.
    HandleReleased,
    /// The catalog has no entry for this asset id.
    AssetIdNotFound(AssetId),
    /// The catalog has no entry for this key.
    AssetKeyNotFound(String),
    /// The asset has fewer dependencies than the requested index.
    InvalidDependencyIndex,
    /// Fewer assets depend on this one than the requested index.
    InvalidDependentIndex,
    /// The group has fewer recorded errors than the requested index.
    InvalidGroupErrorIndex,
    /// The handle is live but does not hold a loaded asset of this type.
    NotLoaded(&'static str),
    /// The loader refused the load or the reload.
    Asset(acacia_loader::AssetError),
}

impl std::fmt::Display for AssetOpError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            AssetOpError::NoAssetServer => write!(f, "AssetServer not found"),
            AssetOpError::InvalidHandle => write!(f, "invalid asset handle"),
            AssetOpError::InvalidAssetOrGroupHandle => write!(f, "invalid asset or group handle"),
            AssetOpError::InvalidGroupHandle => write!(f, "invalid asset group handle"),
            AssetOpError::HandleReleased => {
                write!(f, "asset handle is released or reference count overflowed")
            }
            AssetOpError::AssetIdNotFound(id) => write!(f, "asset id not found: {id}"),
            AssetOpError::AssetKeyNotFound(key) => write!(f, "asset key not found: {key}"),
            AssetOpError::InvalidDependencyIndex => write!(f, "invalid dependency index"),
            AssetOpError::InvalidDependentIndex => write!(f, "invalid dependent index"),
            AssetOpError::InvalidGroupErrorIndex => write!(f, "invalid group error index"),
            AssetOpError::NotLoaded(type_name) => {
                write!(f, "handle is not a loaded {type_name}")
            }
            AssetOpError::Asset(error) => write!(f, "{error}"),
        }
    }
}

impl std::error::Error for AssetOpError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            AssetOpError::Asset(error) => Some(error),
            _ => None,
        }
    }
}

impl From<acacia_loader::AssetError> for AssetOpError {
    fn from(error: acacia_loader::AssetError) -> Self {
        AssetOpError::Asset(error)
    }
}
