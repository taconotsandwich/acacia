//! Cycle-free leaf crate holding Acacia's runtime value tree and the hand-rolled
//! binary codecs shared by loader formats. Runtime crates use [`Value`] and
//! [`Table`] without carrying a text-format DOM or parser.
//!
//! It is extracted from `acacia-loader` so crates that only need to read binary
//! data can depend on the codec without pulling in `acacia-loader` (and the
//! dependency cycle that would create).

pub mod binary_io;
pub mod binary_value;
pub mod typed_payload;
pub mod value;

#[cfg(any(feature = "authoring", test))]
pub use value::to_value;
pub use value::{from_value, Table, Value, ValueError};

/// Errors produced while decoding a binary payload.
#[derive(Debug, thiserror::Error)]
pub enum BinaryError {
    #[error("{0}")]
    Deserialize(String),
}
