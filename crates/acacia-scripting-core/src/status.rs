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
    /// The operation needs a resource that is still loading, so it has nothing
    /// to answer with yet. Not an error: retry on a later frame, once the load
    /// has resolved.
    NotReady = 16,
    /// The installed platform backend cannot perform the requested operation.
    Unsupported = 17,
}

#[cfg(test)]
#[path = "tests/status/mod.rs"]
mod tests;
