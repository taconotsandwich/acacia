/// Status codes returned by all `extern "C"` FFI functions.
#[repr(u32)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusCode {
    Ok = 0,
    EntityDead = 1,
    ComponentNotFound = 2,
    ScriptNotFound = 3,
    InvalidArgument = 4,
    InternalError = 5,
    AlreadyExists = 6,
    MissingRequiredComponent = 7,
    PoolFull = 8,
    InvalidHandle = 9,
    /// The operation would violate the target node's dimension contract: e.g.
    /// inserting a transform onto a general node, a 2D transform onto a 3D node,
    /// or wiring a parent edge between mismatched dimensions.
    DimensionMismatch = 10,
    ReferenceNotFound = 11,
    ReferenceOwnerMismatch = 12,
    ReferenceContractMismatch = 13,
    ReferenceTypeMismatch = 14,
    ReferenceLayoutMismatch = 15,
    /// The required resource is not ready for this operation: it may still be
    /// loading or be in use by the current render snapshot. Retry once the
    /// resource becomes available; the operation's diagnostic identifies when.
    NotReady = 16,
    /// The installed platform backend cannot perform the requested operation.
    Unsupported = 17,
}

impl acacia_ffi_abi::ExportReturn for StatusCode {
    fn panic_value() -> Self {
        Self::InternalError
    }
}

impl From<acacia_ffi_abi::ArgError> for StatusCode {
    /// A rejected FFI argument is always [`StatusCode::InvalidArgument`].
    fn from(_: acacia_ffi_abi::ArgError) -> Self {
        Self::InvalidArgument
    }
}

#[cfg(feature = "std")]
impl From<acacia_ffi_abi::HandleError> for StatusCode {
    fn from(err: acacia_ffi_abi::HandleError) -> Self {
        match err {
            acacia_ffi_abi::HandleError::Null => Self::InvalidArgument,
            acacia_ffi_abi::HandleError::NotLive => Self::InvalidHandle,
        }
    }
}

#[cfg(test)]
#[path = "tests/status/mod.rs"]
mod tests;
