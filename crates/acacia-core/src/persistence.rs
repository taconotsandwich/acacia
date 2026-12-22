//! Shared persistence wire/record data shapes and error types.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use core::fmt;

use serde::{Deserialize, Serialize};

use crate::__private::sync::Mutex;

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

/// Summary metadata for one occupied save slot.
#[derive(Clone, Debug, PartialEq)]
pub struct SaveSlotInfo {
    /// The slot's name.
    pub name: String,
    /// The version of the save type that wrote the slot.
    pub data_version: i32,
    /// When the save was written, in seconds since the Unix epoch.
    pub timestamp: i64,
    /// The play time recorded with the save, when present.
    pub playtime_seconds: Option<f32>,
    /// The thumbnail recorded with the save, when present.
    pub thumbnail: Option<SaveThumbnail>,
    /// The metadata written with the save.
    pub custom_metadata: BTreeMap<String, String>,
}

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
pub struct SaveMetadata {
    /// Free pairs. A key must not be blank.
    pub custom: BTreeMap<String, String>,
    /// The play time, in seconds; stored as `playtime_seconds`, over a custom
    /// pair of that key. Finite and not negative.
    pub playtime_seconds: Option<f32>,
    /// The thumbnail, stored in the slot beside the pairs.
    pub thumbnail: Option<SaveThumbnail>,
}

impl SaveMetadata {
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
            pairs.insert(String::from("playtime_seconds"), playtime.to_string());
        }
        Ok(pairs)
    }
}

/// The outcome of reading a typed save slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SaveReadResult<T> {
    /// Whether the slot held a save.
    pub exists: bool,
    /// The decoded save value when `exists` is true.
    pub data: Option<T>,
    /// The version of the save type that wrote the slot, before any upgrade,
    /// when `exists` is true, else `0`.
    pub data_version: i32,
}

impl<T> SaveReadResult<T> {
    /// An empty save slot result.
    pub fn missing() -> Self {
        Self {
            exists: false,
            data: None,
            data_version: 0,
        }
    }

    /// A populated save slot result.
    pub fn found(data: T, data_version: i32) -> Self {
        Self {
            exists: true,
            data: Some(data),
            data_version,
        }
    }
}

/// Whether the save storage backend can currently be reached.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SaveStorageAvailability {
    /// Storage is ready for reads and writes.
    Available,
    /// Storage is not configured or failed its availability check.
    Unavailable,
}

/// Reported availability of save storage.
#[derive(Clone, Debug, PartialEq, Eq)]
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
pub struct AutoSaveConfig<T> {
    /// Save slot written by each auto-save tick.
    pub slot: String,
    /// Seconds between automatic saves (default 300.0).
    pub interval_seconds: f32,
    /// Produces the save payload on each auto-save tick.
    pub data_factory: Box<dyn FnMut() -> T + Send + Sync>,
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
    pub fn new(slot: impl Into<String>, data_factory: impl FnMut() -> T + Send + Sync + 'static) -> Self {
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

/// Opaque subscription handle returned by `Options::on_changed`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct OptionsChangedHandle(u64);

impl OptionsChangedHandle {
    /// Construct a handle from a non-zero raw identifier.
    pub const fn new(raw: u64) -> Self {
        Self(raw)
    }

    /// The underlying numeric identifier.
    pub const fn value(self) -> u64 {
        self.0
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

/// Backend driver behind a pollable [`SaveTask`].
pub trait SaveTaskHandle<T>: Send {
    /// Whether the background operation has finished.
    fn is_done(&self) -> bool;
    /// Take the finished result without blocking, or `None` while pending.
    fn try_take(&mut self) -> Option<Result<T, PersistenceError>>;
}

struct ReadyTaskHandle<T>(Option<Result<T, PersistenceError>>);

impl<T: Send> SaveTaskHandle<T> for ReadyTaskHandle<T> {
    fn is_done(&self) -> bool {
        true
    }

    fn try_take(&mut self) -> Option<Result<T, PersistenceError>> {
        self.0.take()
    }
}

struct MappedTaskHandle<T, U, F> {
    inner: Box<dyn SaveTaskHandle<T>>,
    map: Option<F>,
    _marker: core::marker::PhantomData<fn() -> U>,
}

impl<T, U, F> SaveTaskHandle<U> for MappedTaskHandle<T, U, F>
where
    T: Send + 'static,
    U: Send + 'static,
    F: FnOnce(T) -> Result<U, PersistenceError> + Send + 'static,
{
    fn is_done(&self) -> bool {
        self.inner.is_done()
    }

    fn try_take(&mut self) -> Option<Result<U, PersistenceError>> {
        let result = self.inner.try_take()?;
        let map = self.map.take()?;
        Some(result.and_then(map))
    }
}

/// Pollable handle to an asynchronous save operation, the Rust twin of C#'s
/// `ValueTask<T>` returned by `SaveSystem.*Async`.
///
/// Polling never blocks. Dropping the task detaches it: the operation still
/// runs. The task is `Sync` for any `Send` output, so a script, which must
/// be `Sync`, can hold one.
pub struct SaveTask<T> {
    handle: Mutex<Box<dyn SaveTaskHandle<T>>>,
}

impl<T: Send + 'static> SaveTask<T> {
    /// Create a task that is already complete with `result`.
    pub fn ready(result: Result<T, PersistenceError>) -> Self {
        Self::from_handle(ReadyTaskHandle(Some(result)))
    }

    /// Wrap a backend driver in a [`SaveTask`].
    pub(crate) fn from_handle(handle: impl SaveTaskHandle<T> + 'static) -> Self {
        Self {
            handle: Mutex::new(Box::new(handle)),
        }
    }

    /// Return `true` once the operation has finished.
    pub fn is_done(&self) -> bool {
        self.handle.lock().is_done()
    }

    /// Take the finished result without blocking, returning `Err(self)` if
    /// the operation is still running.
    pub fn try_take(mut self) -> Result<Result<T, PersistenceError>, Self> {
        match self.handle.get_mut().try_take() {
            Some(result) => Ok(result),
            None => Err(self),
        }
    }

    /// Transform the task's output once it completes.
    pub fn map<U: Send + 'static>(
        self,
        f: impl FnOnce(T) -> Result<U, PersistenceError> + Send + 'static,
    ) -> SaveTask<U> {
        SaveTask::from_handle(MappedTaskHandle {
            inner: self.handle.into_inner(),
            map: Some(f),
            _marker: core::marker::PhantomData,
        })
    }
}

#[cfg(test)]
#[path = "tests/persistence.rs"]
mod tests;
