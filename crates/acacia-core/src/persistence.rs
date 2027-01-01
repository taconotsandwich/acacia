//! Shared persistence wire/record data shapes and error types.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use serde::{Deserialize, Serialize};

use crate::Task;

/// Why a persistence operation could not be carried out.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum PersistenceError {
    /// No host installed a persistence seam, so this build cannot reach a store.
    #[error("this build reaches no persistence store")]
    Unavailable,
    /// The world holds no persistence store.
    #[error("the world holds no persistence store")]
    NotConfigured,
    /// An underlying storage I/O error.
    #[error("I/O error: {0}")]
    IO(String),
    /// A storage key is empty, absolute, or escapes the backend root.
    #[error("invalid persistence key: {0}")]
    InvalidKey(String),
    /// A slot name is not 1 to [`MAX_SLOT_NAME_LEN`] characters of `a`-`z`,
    /// `0`-`9`, `-` and `_`.
    #[error(
        "invalid save slot name '{0}': a slot name is 1 to 64 characters of lowercase ASCII \
         letters, digits, '-' and '_'"
    )]
    InvalidSlotName(String),
    /// Writing a new slot would keep more slots than the store allows.
    #[error("the store already keeps its {max_save_slots} save slots")]
    SlotLimitReached {
        /// The number of slots the store keeps.
        max_save_slots: u32,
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
    /// A flush gave up before the store finished the operations started before it.
    #[error("persistence flush timed out with {pending} operation(s) unfinished")]
    FlushTimedOut {
        /// The operations started before the flush that had not finished.
        pending: usize,
    },
    /// The store's worker panicked while running the operation; the panic message.
    #[error("persistence worker panicked: {0}")]
    WorkerPanicked(String),
}

impl PersistenceError {
    /// The byte this error crosses the C ABI as: the value its twin has in C#
    /// `PersistenceError`. A variant keeps its byte for good, and a variant
    /// added to the enum takes the next one.
    pub(crate) fn code(&self) -> u8 {
        match self {
            Self::Unavailable => 0,
            Self::NotConfigured => 1,
            Self::IO(_) => 2,
            Self::InvalidKey(_) => 3,
            Self::InvalidSlotName(_) => 4,
            Self::SlotLimitReached { .. } => 5,
            Self::InvalidData(_) => 6,
            Self::InvalidArgument(_) => 7,
            Self::Serialization { .. } => 8,
            Self::NotRegistered(_) => 9,
            Self::ProtectionUnsupported => 10,
            Self::FlushTimedOut { .. } => 11,
            Self::WorkerPanicked(_) => 12,
        }
    }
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
        Self::IO(alloc::string::ToString::to_string(&error))
    }
}

/// The longest slot name, in bytes.
pub const MAX_SLOT_NAME_LEN: usize = 64;

/// Check that `name` can name a save slot: 1 to [`MAX_SLOT_NAME_LEN`]
/// characters of `a`-`z`, `0`-`9`, `-` and `_`. The name is the slot's storage
/// key on every backend, so it holds no character a file system or a browser
/// key treats apart, and no upper case a case-insensitive file system would
/// fold into another slot.
pub fn validate_slot_name(name: &str) -> Result<(), PersistenceError> {
    let valid = (1..=MAX_SLOT_NAME_LEN).contains(&name.len())
        && name
            .bytes()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'-' || byte == b'_');
    if valid {
        Ok(())
    } else {
        Err(PersistenceError::InvalidSlotName(name.to_string()))
    }
}

/// One stored save document, as persistence storage reads and writes it.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SaveDocument {
    /// The version of the save type that wrote `data`.
    pub data_version: i32,
    /// When the save was written, in seconds since the Unix epoch.
    pub timestamp_unix_seconds: i64,
    /// The metadata written with the save.
    pub metadata: BTreeMap<String, String>,
    /// The thumbnail written with the save.
    pub thumbnail: Option<SaveThumbnail>,
    /// The save's value tree, as `acacia_binary::binary_value` bytes. Storage keeps it opaque.
    pub data: Vec<u8>,
}

/// What one slot write stores: the value tree's bytes, the version of the
/// type that wrote them, the metadata pairs and the thumbnail.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SavePayload {
    /// The save's value tree, as `acacia_binary::binary_value` bytes.
    pub data: Vec<u8>,
    /// The version of the save type that wrote `data`; not negative.
    pub data_version: i32,
    /// The metadata pairs, validated by [`SaveMetadata::to_pairs`].
    pub metadata: BTreeMap<String, String>,
    /// The thumbnail.
    pub thumbnail: Option<SaveThumbnail>,
}

impl SavePayload {
    /// The payload of `data`, written by a type at `data_version`, with
    /// `metadata` validated and flattened.
    pub fn new(data: Vec<u8>, data_version: i32, metadata: Option<&SaveMetadata>) -> Result<Self, PersistenceError> {
        if data_version < 0 {
            return Err(PersistenceError::InvalidArgument(format!(
                "a save data version must not be negative, found {data_version}"
            )));
        }
        let (metadata, thumbnail) = match metadata {
            Some(metadata) => (metadata.to_pairs()?, metadata.thumbnail.clone()),
            None => (BTreeMap::new(), None),
        };
        Ok(Self {
            data,
            data_version,
            metadata,
            thumbnail,
        })
    }
}

/// A save's thumbnail: RGBA8 pixels, four bytes a pixel, the top row first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveThumbnail {
    width: u32,
    height: u32,
    pixels: Vec<u8>,
}

impl SaveThumbnail {
    /// A `width` by `height` thumbnail of `pixels`, which hold exactly
    /// `width * height` RGBA8 pixels. Both sides are at least one pixel.
    pub fn new(width: u32, height: u32, pixels: Vec<u8>) -> Result<Self, PersistenceError> {
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|count| count.checked_mul(4));
        if width == 0 || height == 0 {
            return Err(PersistenceError::InvalidArgument(format!(
                "a save thumbnail is at least one pixel on each side, found {width}x{height}"
            )));
        }
        if expected != Some(pixels.len()) {
            return Err(PersistenceError::InvalidArgument(format!(
                "a {width}x{height} save thumbnail holds {} RGBA8 bytes, found {}",
                u128::from(width) * u128::from(height) * 4,
                pixels.len()
            )));
        }
        Ok(Self { width, height, pixels })
    }

    /// The width in pixels.
    pub fn width(&self) -> u32 {
        self.width
    }

    /// The height in pixels.
    pub fn height(&self) -> u32 {
        self.height
    }

    /// The RGBA8 pixels, four bytes a pixel, the top row first.
    pub fn pixels(&self) -> &[u8] {
        &self.pixels
    }
}

/// Summary metadata for one occupied save slot. Only the store builds one.
#[derive(Clone, Debug, PartialEq)]
#[non_exhaustive]
pub struct SaveSlotInfo {
    /// The slot's name.
    pub name: String,
    /// The version of the save type that wrote the slot.
    pub data_version: i32,
    /// When the save was written, to the second.
    #[cfg(feature = "std")]
    pub timestamp: std::time::SystemTime,
    /// The play time recorded with the save, in seconds, when present.
    pub playtime_seconds: Option<f64>,
    /// The thumbnail recorded with the save, when present.
    pub thumbnail: Option<SaveThumbnail>,
    /// The metadata written with the save.
    pub custom_metadata: BTreeMap<String, String>,
}

impl SaveSlotInfo {
    /// What the slot named `name` lists of the save `document` it holds.
    pub(crate) fn from_document(name: String, document: SaveDocument) -> Result<Self, PersistenceError> {
        Ok(Self {
            name,
            data_version: document.data_version,
            #[cfg(feature = "std")]
            timestamp: system_time(document.timestamp_unix_seconds)?,
            playtime_seconds: document
                .metadata
                .get(PLAYTIME_KEY)
                .and_then(|value| value.parse().ok())
                .filter(|playtime: &f64| playtime.is_finite() && *playtime >= 0.0),
            thumbnail: document.thumbnail,
            custom_metadata: document.metadata,
        })
    }
}

/// The time `seconds` after the Unix epoch, or before it when negative.
#[cfg(feature = "std")]
fn system_time(seconds: i64) -> Result<std::time::SystemTime, PersistenceError> {
    let offset = core::time::Duration::from_secs(seconds.unsigned_abs());
    let time = if seconds < 0 {
        std::time::UNIX_EPOCH.checked_sub(offset)
    } else {
        std::time::UNIX_EPOCH.checked_add(offset)
    };
    time.ok_or_else(|| PersistenceError::InvalidData(format!("save timestamp {seconds} is out of range")))
}

/// The metadata key a save stores its play time under.
const PLAYTIME_KEY: &str = "playtime_seconds";

/// Validates that a persistence metadata key or field name is not blank,
/// matching the managed `RequireName` guard.
pub fn validate_persistence_name(value: &str, what: &str) -> Result<(), PersistenceError> {
    if value.trim().is_empty() {
        return Err(PersistenceError::InvalidArgument(format!("{what} must not be empty.")));
    }
    Ok(())
}

/// What a save records beside its value tree: free pairs, plus the play time
/// and thumbnail a slot listing reads back.
#[derive(Clone, Debug, Default, PartialEq)]
#[non_exhaustive]
pub struct SaveMetadata {
    /// Free pairs. A key must not be blank.
    pub custom: BTreeMap<String, String>,
    /// The play time, in seconds; stored as `playtime_seconds`, over a custom
    /// pair of that key. Finite and not negative.
    pub playtime_seconds: Option<f64>,
    /// The thumbnail, stored in the slot beside the pairs.
    pub thumbnail: Option<SaveThumbnail>,
}

impl SaveMetadata {
    /// This metadata with the free pair `key` and `value`, over one of that key.
    #[must_use]
    pub fn with_custom(mut self, key: impl Into<String>, value: impl Into<String>) -> Self {
        self.custom.insert(key.into(), value.into());
        self
    }

    /// This metadata with the play time `seconds`.
    #[must_use]
    pub fn with_playtime_seconds(mut self, seconds: f64) -> Self {
        self.playtime_seconds = Some(seconds);
        self
    }

    /// This metadata with `thumbnail`.
    #[must_use]
    pub fn with_thumbnail(mut self, thumbnail: SaveThumbnail) -> Self {
        self.thumbnail = Some(thumbnail);
        self
    }

    /// Validate and flatten the pairs and play time into the stored key/value
    /// pairs. The thumbnail is stored apart from them.
    pub fn to_pairs(&self) -> Result<BTreeMap<String, String>, PersistenceError> {
        let mut pairs = BTreeMap::new();
        for (key, value) in &self.custom {
            validate_persistence_name(key, "A save metadata key")?;
            pairs.insert(key.clone(), value.clone());
        }
        if let Some(playtime) = self.playtime_seconds {
            if !playtime.is_finite() || playtime < 0.0 {
                return Err(PersistenceError::InvalidArgument(String::from(
                    "The save play time must be finite and not negative.",
                )));
            }
            pairs.insert(String::from(PLAYTIME_KEY), playtime.to_string());
        }
        Ok(pairs)
    }
}

/// The save a typed read found in a slot. Only the store builds one.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct SaveReadResult<T> {
    /// The decoded save value.
    pub data: T,
    /// The version of the save type that wrote the slot, before any upgrade.
    pub data_version: i32,
}

impl<T> SaveReadResult<T> {
    pub(crate) fn new(data: T, data_version: i32) -> Self {
        Self { data, data_version }
    }
}

/// Whether the save storage backend can currently be reached.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
#[non_exhaustive]
#[repr(u8)]
pub enum SaveStorageAvailability {
    /// Storage is not configured or failed its availability check.
    #[default]
    Unavailable,
    /// Storage is ready for reads and writes.
    Available,
}

/// Reported availability of save storage.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
#[non_exhaustive]
pub struct SaveStorageStatus {
    /// Whether storage is available.
    pub availability: SaveStorageAvailability,
    /// Diagnostic detail when unavailable, empty when available.
    pub detail: String,
}

impl SaveStorageStatus {
    /// Whether storage is available.
    pub fn is_available(&self) -> bool {
        self.availability == SaveStorageAvailability::Available
    }

    /// Build an available storage status.
    pub fn available() -> Self {
        Self {
            availability: SaveStorageAvailability::Available,
            detail: String::new(),
        }
    }

    /// Build an unavailable storage status with a diagnostic detail.
    pub fn unavailable(detail: impl Into<String>) -> Self {
        Self {
            availability: SaveStorageAvailability::Unavailable,
            detail: detail.into(),
        }
    }
}

/// Configuration for periodic automatic saves of type `T`.
#[non_exhaustive]
pub struct AutoSaveConfig<T> {
    /// Save slot written by each auto-save tick.
    pub slot: String,
    /// Seconds between automatic saves (default 300.0).
    pub interval_seconds: f32,
    /// Produces the save payload on each auto-save tick. Its error fails that
    /// auto-save, and the next one runs after another interval.
    pub data_factory: Box<dyn FnMut() -> Result<T, PersistenceError> + Send + Sync>,
    /// Optional metadata factory invoked alongside `data_factory`.
    pub metadata_factory: Option<Box<dyn FnMut() -> Option<SaveMetadata> + Send + Sync>>,
    /// Runs when an auto-save starts, before `data_factory`.
    pub on_started: Option<Box<dyn FnMut() + Send + Sync>>,
    /// Runs once an auto-save has written its slot.
    pub on_completed: Option<Box<dyn FnMut() + Send + Sync>>,
    /// Runs with the error when an auto-save fails, building its payload or
    /// writing it. Each start ends in `on_completed` or `on_failed`, unless the
    /// auto-save is configured again first.
    pub on_failed: Option<AutoSaveFailedCallback>,
}

impl<T> AutoSaveConfig<T> {
    /// Default auto-save interval, matching C# `AutoSaveConfig<T>.IntervalSeconds`.
    pub const DEFAULT_INTERVAL_SECONDS: f32 = 300.0;

    /// Create an auto-save configuration with the default 300-second interval.
    pub fn new(
        slot: impl Into<String>,
        data_factory: impl FnMut() -> Result<T, PersistenceError> + Send + Sync + 'static,
    ) -> Self {
        Self {
            slot: slot.into(),
            interval_seconds: Self::DEFAULT_INTERVAL_SECONDS,
            data_factory: Box::new(data_factory),
            metadata_factory: None,
            on_started: None,
            on_completed: None,
            on_failed: None,
        }
    }

    /// This configuration saving every `seconds`.
    #[must_use]
    pub fn with_interval_seconds(mut self, seconds: f32) -> Self {
        self.interval_seconds = seconds;
        self
    }

    /// This configuration recording what `factory` returns with each save.
    #[must_use]
    pub fn with_metadata_factory(
        mut self,
        factory: impl FnMut() -> Option<SaveMetadata> + Send + Sync + 'static,
    ) -> Self {
        self.metadata_factory = Some(Box::new(factory));
        self
    }

    /// This configuration running `callback` when an auto-save starts.
    #[must_use]
    pub fn with_on_started(mut self, callback: impl FnMut() + Send + Sync + 'static) -> Self {
        self.on_started = Some(Box::new(callback));
        self
    }

    /// This configuration running `callback` once an auto-save has written its slot.
    #[must_use]
    pub fn with_on_completed(mut self, callback: impl FnMut() + Send + Sync + 'static) -> Self {
        self.on_completed = Some(Box::new(callback));
        self
    }

    /// This configuration running `callback` with the error of a failed auto-save.
    #[must_use]
    pub fn with_on_failed(mut self, callback: impl FnMut(&PersistenceError) + Send + Sync + 'static) -> Self {
        self.on_failed = Some(Box::new(callback));
        self
    }
}

/// The callback an auto-save runs with the error that failed it.
pub type AutoSaveFailedCallback = Box<dyn FnMut(&PersistenceError) + Send + Sync>;

/// Type-erased factory invoked on each auto-save tick.
pub type RawAutoSaveFactory = Box<dyn FnMut() -> Result<SavePayload, PersistenceError> + Send + Sync>;

/// Type-erased automatic save configuration crossing the persistence seam.
pub struct RawAutoSaveConfig {
    /// Save slot written by each auto-save tick.
    pub slot: String,
    /// Seconds between automatic saves.
    pub interval_seconds: f32,
    /// Produces the payload of each tick's write.
    pub payload_factory: RawAutoSaveFactory,
    /// Runs when an auto-save starts, before `payload_factory`.
    pub on_started: Option<Box<dyn FnMut() + Send + Sync>>,
    /// Runs once an auto-save has written its slot.
    pub on_completed: Option<Box<dyn FnMut() + Send + Sync>>,
    /// Runs with the error when an auto-save fails.
    pub on_failed: Option<AutoSaveFailedCallback>,
}

/// A subscription to one options type, which `Options::on_changed` returns and
/// `Options::remove_on_changed` takes. Only the store makes one.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OptionsChangedHandle(u64);

impl OptionsChangedHandle {
    pub(crate) const fn new(raw: u64) -> Self {
        Self(raw)
    }
}

/// One stored field of a save or options type: its key and type name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersistenceFieldSchema {
    /// The field's stored key name.
    pub name: String,
    /// The field's type name.
    pub type_name: String,
}

impl PersistenceFieldSchema {
    /// Construct one field schema.
    pub fn new(name: impl Into<String>, type_name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            type_name: type_name.into(),
        }
    }
}

/// Schema describing a registered save or options type.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PersistenceTypeSchema {
    /// Canonical type name.
    pub name: String,
    /// Short display name (simple name).
    pub display_name: String,
    /// Options type id (XXH64 of `name`), present for options types.
    pub options_type_id: Option<u64>,
    /// Stored fields in UTF-8 key order.
    pub fields: Vec<PersistenceFieldSchema>,
}

impl PersistenceTypeSchema {
    /// Construct one type schema.
    pub fn new(
        name: impl Into<String>,
        display_name: impl Into<String>,
        options_type_id: Option<u64>,
        fields: Vec<PersistenceFieldSchema>,
    ) -> Self {
        Self {
            name: name.into(),
            display_name: display_name.into(),
            options_type_id,
            fields,
        }
    }
}

/// A [`Task`] that fails with a [`PersistenceError`]: what every asynchronous
/// save and options call returns, the Rust twin of the awaitable C#'s
/// `SaveSystem.*Async` returns.
pub type SaveTask<T> = Task<T, PersistenceError>;

#[cfg(test)]
#[path = "tests/persistence.rs"]
mod tests;
