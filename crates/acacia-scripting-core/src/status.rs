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
    /// or wiring a parent edge between mismatched dimensions. See
    /// `V1 node-dimensionality invariant`.
    DimensionMismatch = 10,
    ReferenceNotFound = 11,
    ReferenceOwnerMismatch = 12,
    ReferenceContractMismatch = 13,
    ReferenceTypeMismatch = 14,
    ReferenceLayoutMismatch = 15,
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::mem;

    #[test]
    fn status_code_size() {
        assert_eq!(mem::size_of::<StatusCode>(), 4);
    }

    #[test]
    fn status_code_discriminants() {
        assert_eq!(StatusCode::Ok as u32, 0);
        assert_eq!(StatusCode::EntityDead as u32, 1);
        assert_eq!(StatusCode::ComponentNotFound as u32, 2);
        assert_eq!(StatusCode::ScriptNotFound as u32, 3);
        assert_eq!(StatusCode::InvalidArgument as u32, 4);
        assert_eq!(StatusCode::InternalError as u32, 5);
        assert_eq!(StatusCode::AlreadyExists as u32, 6);
        assert_eq!(StatusCode::MissingRequiredComponent as u32, 7);
        assert_eq!(StatusCode::PoolFull as u32, 8);
        assert_eq!(StatusCode::InvalidHandle as u32, 9);
        assert_eq!(StatusCode::DimensionMismatch as u32, 10);
        assert_eq!(StatusCode::ReferenceNotFound as u32, 11);
        assert_eq!(StatusCode::ReferenceOwnerMismatch as u32, 12);
        assert_eq!(StatusCode::ReferenceContractMismatch as u32, 13);
        assert_eq!(StatusCode::ReferenceTypeMismatch as u32, 14);
        assert_eq!(StatusCode::ReferenceLayoutMismatch as u32, 15);
    }
}
