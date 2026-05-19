/// Marker trait for types that support Acacia-compatible serialization.
///
/// This trait is automatically implemented by the `#[derive(AcaciaSerialize)]`
/// proc-macro from `acacia-derive`. It serves as a seam so that the engine can
/// constrain generic parameters on `AcaciaSerialize` without coupling callers
/// directly to serde.
///
/// Implementors are expected to also implement `serde::Serialize`.
pub trait AcaciaSerialize: serde::Serialize {}
