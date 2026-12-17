//! Shared persistence wire/record data shapes and error types.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::{String, ToString};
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
    IO(String),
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

/// Validates that a persistence metadata key, thumbnail path, or field name is
/// not blank, matching the managed `RequireName` guard.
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
    /// The thumbnail path; stored as `thumbnail_path`, over a custom pair of
    /// that key. Must not be blank.
    pub thumbnail_path: Option<String>,
}

impl SaveMetadata {
    /// Insert a custom metadata entry.
    pub fn insert(&mut self, key: impl Into<String>, value: impl Into<String>) -> Option<String> {
        self.custom.insert(key.into(), value.into())
    }

    /// Look up a custom metadata entry by key.
    pub fn get(&self, key: &str) -> Option<&str> {
        self.custom.get(key).map(String::as_str)
    }

    /// Validate and flatten metadata into the stored key/value pairs.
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
        if let Some(path) = &self.thumbnail_path {
            validate_persistence_name(path, "The save thumbnail path")?;
            pairs.insert(String::from("thumbnail_path"), path.clone());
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
    /// The save document's schema version when `exists` is true, else `0`.
    pub schema_version: u32,
}

impl<T> SaveReadResult<T> {
    /// An empty save slot result.
    pub fn missing() -> Self {
        Self {
            exists: false,
            data: None,
            schema_version: 0,
        }
    }

    /// A populated save slot result.
    pub fn found(data: T, schema_version: u32) -> Self {
        Self {
            exists: true,
            data: Some(data),
            schema_version,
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
    pub slot_index: u32,
    /// Seconds between automatic saves (default 300.0).
    pub interval_seconds: f32,
    /// Produces the save payload on each auto-save tick.
    pub data_factory: Box<dyn FnMut() -> T + Send + Sync>,
    /// Optional metadata factory invoked alongside `data_factory`.
    pub metadata_factory: Option<Box<dyn FnMut() -> Option<SaveMetadata> + Send + Sync>>,
}

impl<T> AutoSaveConfig<T> {
    /// Default auto-save interval, matching C# `AutoSaveConfig<T>.IntervalSeconds`.
    pub const DEFAULT_INTERVAL_SECONDS: f32 = 300.0;

    /// Create an auto-save configuration with the default 300-second interval.
    pub fn new(slot_index: u32, data_factory: impl FnMut() -> T + Send + Sync + 'static) -> Self {
        Self {
            slot_index,
            interval_seconds: Self::DEFAULT_INTERVAL_SECONDS,
            data_factory: Box::new(data_factory),
            metadata_factory: None,
        }
    }
}

/// Encoded save bytes and validated metadata pairs produced by an auto-save tick.
pub type RawAutoSavePayload = (Vec<u8>, BTreeMap<String, String>);

/// Type-erased factory invoked on each auto-save tick.
pub type RawAutoSaveFactory = Box<dyn FnMut() -> Result<RawAutoSavePayload, PersistenceError> + Send + Sync>;

/// Type-erased automatic save configuration crossing the persistence seam.
pub struct RawAutoSaveConfig {
    /// Save slot written by each auto-save tick.
    pub slot_index: u32,
    /// Seconds between automatic saves.
    pub interval_seconds: f32,
    /// Produces the encoded save bytes and validated metadata pairs on each tick.
    pub payload_factory: RawAutoSaveFactory,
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
    fn is_complete(&self) -> bool;
    /// Take the finished result without blocking, or `None` while pending.
    fn try_take(&mut self) -> Option<Result<T, PersistenceError>>;
    /// Block until the background operation finishes and return its result.
    fn wait(self: Box<Self>) -> Result<T, PersistenceError>;
    /// Discard the task and drop any pending result.
    fn cancel(self: Box<Self>);
}

struct ReadyTaskHandle<T>(Option<Result<T, PersistenceError>>);

impl<T: Send> SaveTaskHandle<T> for ReadyTaskHandle<T> {
    fn is_complete(&self) -> bool {
        true
    }

    fn try_take(&mut self) -> Option<Result<T, PersistenceError>> {
        self.0.take()
    }

    fn wait(mut self: Box<Self>) -> Result<T, PersistenceError> {
        self.0
            .take()
            .unwrap_or_else(|| Err(PersistenceError::InvalidData(String::from("save task already taken"))))
    }

    fn cancel(self: Box<Self>) {}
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
    fn is_complete(&self) -> bool {
        self.inner.is_complete()
    }

    fn try_take(&mut self) -> Option<Result<U, PersistenceError>> {
        let result = self.inner.try_take()?;
        let map = self.map.take()?;
        Some(result.and_then(map))
    }

    fn wait(mut self: Box<Self>) -> Result<U, PersistenceError> {
        let result = self.inner.wait()?;
        let map = self
            .map
            .take()
            .ok_or_else(|| PersistenceError::InvalidData(String::from("save task already taken")))?;
        map(result)
    }

    fn cancel(self: Box<Self>) {
        self.inner.cancel();
    }
}

/// Pollable handle to an asynchronous save operation, the Rust twin of C#'s
/// `ValueTask<T>` returned by `SaveSystem.*Async`.
pub struct SaveTask<T> {
    handle: Box<dyn SaveTaskHandle<T>>,
}

impl<T: Send + 'static> SaveTask<T> {
    /// Create a task that is already complete with `result`.
    pub fn ready(result: Result<T, PersistenceError>) -> Self {
        Self {
            handle: Box::new(ReadyTaskHandle(Some(result))),
        }
    }

    /// Wrap a backend driver in a [`SaveTask`].
    pub fn from_handle(handle: impl SaveTaskHandle<T> + 'static) -> Self {
        Self {
            handle: Box::new(handle),
        }
    }

    /// Return `true` once the operation has completed.
    pub fn is_complete(&self) -> bool {
        self.handle.is_complete()
    }

    /// Take the completed result without blocking, returning `Err(self)` if
    /// the operation is still running.
    pub fn try_take(mut self) -> Result<Result<T, PersistenceError>, Self> {
        match self.handle.try_take() {
            Some(result) => Ok(result),
            None => Err(self),
        }
    }

    /// Wait for the operation to complete and return its result.
    pub fn wait(self) -> Result<T, PersistenceError> {
        self.handle.wait()
    }

    /// Cancel and dispose of the task without waiting for its result.
    pub fn cancel(self) {
        self.handle.cancel();
    }

    /// Transform the task's output once it completes.
    pub fn map<U: Send + 'static>(
        self,
        f: impl FnOnce(T) -> Result<U, PersistenceError> + Send + 'static,
    ) -> SaveTask<U> {
        SaveTask {
            handle: Box::new(MappedTaskHandle {
                inner: self.handle,
                map: Some(f),
                _marker: core::marker::PhantomData,
            }),
        }
    }
}
