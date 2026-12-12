//! Loader for the strict `field_map.bin` metadata emitted from shipped woven
//! IL. Each entry describes a script type's ECS-backed serialized field blob
//! layout and its canonical layout fingerprint.
//!
//! The implementation is split by concern into focused submodules; this
//! entrypoint wires them together and defines the public field-map surface.
//!
//! - [`types`]: value types, tag constants, format version, and `u64` helpers.
//! - [`container`]: the `ACSF` header + blob-table parser (`load`/`parse_field_map`).
//! - [`fixed_blob`]: fixed-layout blob <-> Acacia values.
//! - [`dynamic_field`]: variable-size field wire format <-> Acacia values.
//! - [`array_element`]: in-place element access over the array/list payload.
//! - [`hash_collection`]: indexed dictionary/hash-set payload access.
//! - [`cursor`]: little-endian byte-cursor primitives.
//! - [`resource`]: the ECS `FieldMapResource` world resource.

use alloc::string::String;

pub const BEHAVIOR_MANIFEST_SCHEMA: u64 = 0;

/// One refused script type, carrying the validation text that refused it.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct QuarantinedScript {
    pub name: String,
    pub reason: String,
}

impl QuarantinedScript {
    pub fn new(name: impl Into<String>, reason: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            reason: reason.into(),
        }
    }
}

#[cfg(feature = "managed-data")]
include!("field_map/reflection.rs");
