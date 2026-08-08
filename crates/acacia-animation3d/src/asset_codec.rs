//! The single bincode configuration for every baked animation asset.
//!
//! `.acskeleton`, `.animclip`, `.acskin`, `.acmorph`, the montage/graph
//! descriptors and the motion-matching database all share one on-disk
//! encoding. Producers (`acacia-import`, `acacia-model-import`) and the asset
//! loaders in this crate both go through here so the format is defined in
//! exactly one place: changing [`config`] re-bakes every animation asset at
//! once, and nothing can drift half a format behind.
//!
//! [`bincode::config::legacy`] is little-endian + fixed-int, which is the
//! encoding bincode 1.x's standalone `serialize` / `deserialize` produced, so
//! assets baked by earlier engine builds still load byte-for-byte.

use bincode::config::Config;
use serde::de::DeserializeOwned;
use serde::Serialize;

/// The on-disk configuration shared by every baked animation asset.
pub fn config() -> impl Config {
    bincode::config::legacy()
}

/// Encode a baked animation asset.
pub fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>, bincode::error::EncodeError> {
    bincode::serde::encode_to_vec(value, config())
}

/// Decode a baked animation asset. Trailing bytes are ignored, matching the
/// tolerant behaviour the loaders had before this module existed.
pub fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, bincode::error::DecodeError> {
    bincode::serde::decode_from_slice::<T, _>(bytes, config()).map(|(value, _)| value)
}
