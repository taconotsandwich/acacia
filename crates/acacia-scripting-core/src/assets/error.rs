use acacia_core::AssetId;

/// Why an asset operation could not be carried out.
///
/// The operations return this instead of writing a code and a message into the
/// managed error buffer: a caller that is not the C ABI - a Rust script, a
/// test, an engine system - gets the failure as a value and decides what to do
/// with it. The C entry points turn it back into the status code and error
/// string managed code expects.
#[derive(Debug, thiserror::Error)]
pub enum AssetOpError {
    /// The world has no `AssetServer` resource.
    #[error("AssetServer not found")]
    NoAssetServer,
    /// No live asset handle stands for this id.
    #[error("invalid asset handle")]
    InvalidHandle,
    /// Neither the asset table nor the group table knows this id.
    #[error("invalid asset or group handle")]
    InvalidAssetOrGroupHandle,
    /// No live group handle stands for this id.
    #[error("invalid asset group handle")]
    InvalidGroupHandle,
    /// The handle was already released, or its reference count would overflow.
    #[error("asset handle is released or reference count overflowed")]
    HandleReleased,
    /// The catalog has no entry for this asset id.
    #[error("asset id not found: {0}")]
    AssetIdNotFound(AssetId),
    /// The catalog has no entry for this key.
    #[error("asset key not found: {0}")]
    AssetKeyNotFound(String),
    /// The asset has fewer dependencies than the requested index.
    #[error("invalid dependency index")]
    InvalidDependencyIndex,
    /// Fewer assets depend on this one than the requested index.
    #[error("invalid dependent index")]
    InvalidDependentIndex,
    /// The group has fewer recorded errors than the requested index.
    #[error("invalid group error index")]
    InvalidGroupErrorIndex,
    /// The handle is live but does not hold a loaded asset of this type.
    #[error("handle is not a loaded {0}")]
    NotLoaded(&'static str),
    /// The loader refused the load or the reload.
    #[error("{0}")]
    Asset(#[from] acacia_loader::AssetError),
}
