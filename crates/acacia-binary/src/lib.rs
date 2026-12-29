#![forbid(unsafe_code)]
#![cfg_attr(not(feature = "std"), no_std)]

//! Cycle-free leaf crate holding Acacia's runtime value tree and the hand-rolled
//! binary codecs shared by loader formats. Runtime crates use [`Value`] and
//! [`Table`] without carrying a text-format DOM or parser.
//!
//! It is extracted from `acacia-loader` so crates that only need to read binary
//! data can depend on the codec without pulling in `acacia-loader` (and the
//! dependency cycle that would create).

extern crate alloc;

#[cfg(all(test, not(feature = "std")))]
extern crate std;

use alloc::string::String;

pub mod binary_io;
pub mod binary_value;
pub mod script;
pub mod typed_payload;
pub mod value;

pub use value::{
    Table, Value, ValueError, f32_to_decimal_f64, f32_to_value, from_value, to_value, u64_to_value, value_to_u64,
};

/// Errors produced while encoding or decoding a binary payload.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum BinaryError {
    #[error("{0}")]
    Deserialize(String),
    /// A value's `Serialize` implementation rejected encoding.
    #[error("{0}")]
    Serialize(String),
    /// A length or count is too large for the prefix that stores it.
    #[error("binary io: {what} length {len} exceeds {max}")]
    Length { what: &'static str, len: usize, max: u32 },
}
