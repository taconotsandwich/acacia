//! Shared persistence wire/record data shapes and error types.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use serde::{Deserialize, Serialize};

/// Why a persistence operation could not be carried out.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum PersistenceError {
    /// No host installed a persistence seam, so this build cannot reach a store.
    #[error("this build reaches no persistence store")]
    Unavailable,
    /// The world holds no persistence store.
    #[error("the world holds no persistence store")]
    NotConfigured,
    /// An underlying storage I/O error.
    #[error("I/O error: {0}")]
    Io(String),
    /// A storage key is empty, absolute, or escapes the backend root.
    #[error("invalid persistence key: {0}")]
    InvalidKey(String),
    /// The slot index lies outside the store's configured range.
    #[error("slot index {slot_index} is outside configured range 0..{max_save_slots}")]
    InvalidSlot {
        /// The slot index asked for.
        slot_index: u32,
        /// The number of slots the store keeps.
        max_save_slots: u32,
    },
    /// A stored save document uses a schema version this build does not support.
    #[error("save schema: unsupported version {actual}; expected {expected}")]
    UnsupportedSchema {
        /// The expected save schema version.
        expected: u32,
        /// The schema version found in the document.
        actual: u32,
    },
    /// Stored persistence data is malformed, corrupted, or fails protection checks.
    #[error("invalid persistence data: {0}")]
    InvalidData(String),
    /// A caller passed an invalid argument (blank key, negative play time, unknown field).
    #[error("{0}")]
    InvalidArgument(String),
    /// A value tree could not be encoded or decoded.
    #[error("{}", format_serialization_error(.path.as_deref(), .message))]
    Serialization {
        /// The field or element path where serialization failed, if known.
        path: Option<String>,
        /// What failed while encoding or decoding the value tree.
        message: String,
    },
    /// A save or options type was used before being registered.
    #[error("persistence type is not registered: {0}")]
    NotRegistered(String),
    /// Persistence protection is not supported on this platform.
    #[error("browser persistence protection is not supported")]
    ProtectionUnsupported,
}

fn format_serialization_error<'a>(path: Option<&'a str>, message: &'a str) -> SerializationDisplay<'a> {
    SerializationDisplay { path, message }
}

struct SerializationDisplay<'a> {
    path: Option<&'a str>,
    message: &'a str,
}

impl fmt::Display for SerializationDisplay<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.path {
            Some(path) if !path.is_empty() => write!(f, "{path}: {}", self.message),
            _ => f.write_str(self.message),
        }
    }
}

#[cfg(feature = "std")]
impl From<std::io::Error> for PersistenceError {
    fn from(error: std::io::Error) -> Self {
        Self::Io(alloc::string::ToString::to_string(&error))
    }
}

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
    #[serde(rename = "timestamp_unix_seconds")]
    pub timestamp: i64,
    /// The play time recorded with the save, when present.
    pub playtime_seconds: Option<f32>,
    /// The thumbnail path recorded with the save, when present.
    pub thumbnail_path: Option<String>,
    /// The metadata written with the save.
    #[serde(rename = "metadata")]
    pub custom_metadata: BTreeMap<String, String>,
}
