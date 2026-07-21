//! Cycle-free leaf crate holding the hand-rolled binary codec shared by the
//! Acacia loader formats: the little-endian, length-prefixed, bounds-checked
//! primitives in [`binary_io`] and the `AVAL` [`toml::Value`] codec in
//! [`binary_value`].
//!
//! It is extracted from `acacia-loader` so crates that only need to read binary
//! data can depend on the codec without pulling in `acacia-loader` (and the
//! dependency cycle that would create).

pub mod binary_io;
pub mod binary_value;

/// Errors produced while decoding a binary payload.
#[derive(Debug, thiserror::Error)]
pub enum BinaryError {
    #[error("{0}")]
    Deserialize(String),
}
