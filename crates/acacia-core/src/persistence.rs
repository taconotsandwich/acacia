//! Shared persistence wire/record data shapes.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use serde::{Deserialize, Serialize};

/// One stored save document, as persistence storage reads and writes it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SaveDocument {
    /// The storage document schema version.
    pub schema_version: u32,
    /// When the save was written, in seconds since the Unix epoch.
    pub timestamp_unix_seconds: i64,
    /// The metadata written with the save.
    pub metadata: BTreeMap<String, String>,
    /// The save's value tree, as `acacia_binary::binary_value` bytes. Storage keeps it opaque.
    pub data: Vec<u8>,
}

/// Summary metadata for one occupied save slot.
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SaveSlotInfo {
    /// The save slot index.
    pub slot_index: u32,
    /// The storage document schema version.
    pub schema_version: u32,
    /// When the save was written, in seconds since the Unix epoch.
    pub timestamp_unix_seconds: i64,
    /// The play time recorded with the save, when present.
    pub playtime_seconds: Option<f64>,
    /// The thumbnail path recorded with the save, when present.
    pub thumbnail_path: Option<String>,
    /// The metadata written with the save.
    pub metadata: BTreeMap<String, String>,
}
