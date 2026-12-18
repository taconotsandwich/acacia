#![forbid(unsafe_code)]

mod clock;
mod options;
mod registry;
mod saves;
mod worker;

mod backend_console;
mod backend_fs;
#[cfg(target_arch = "wasm32")]
mod backend_local_storage;
mod backend_protected;

pub mod script;

use acacia_binary::{BinaryError, binary_io::read_bytes};
use acacia_core::{PersistenceError, RawAutoSaveConfig, Resource};
use acacia_tree::{LoadMode, TreeObject};
use std::collections::BTreeMap;
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use worker::{Operation, Runner, Worker};

pub use acacia_core::{
    AutoSaveConfig, OptionsChangedHandle, PersistenceFieldSchema, PersistenceTypeSchema, SaveDocument, SaveMetadata,
    SaveReadResult, SaveSlotInfo, SaveStorageAvailability, SaveStorageStatus, SaveTask,
};
pub use backend_console::{ConsolePersistenceProvider, ConsoleSdkBackend};
pub use backend_fs::FilesystemBackend;
#[cfg(target_arch = "wasm32")]
pub use backend_local_storage::LocalStorageBackend;
pub use backend_protected::{PersistenceEncryption, PersistenceIntegrity, PersistenceProtection, ProtectedBackend};
pub use options::{Options, OptionsDocument, OptionsEntry};
pub use registry::PersistenceRegistry;
pub use saves::SAVE_SCHEMA;

pub(crate) fn validate_key(key: &str) -> Result<(), PersistenceError> {
    if key.is_empty() {
        return Err(PersistenceError::InvalidKey(key.to_string()));
    }

    let rel = Path::new(key);
    if rel.is_absolute() {
        return Err(PersistenceError::InvalidKey(key.to_string()));
    }

    for component in rel.components() {
        if !matches!(component, Component::Normal(_)) {
            return Err(PersistenceError::InvalidKey(key.to_string()));
        }
    }

    Ok(())
}

pub(crate) fn sanitize_app_name(app_name: &str) -> String {
    let mut out = String::with_capacity(app_name.len().max(1));
    for ch in app_name.chars() {
        if ch.is_ascii_alphanumeric() || matches!(ch, '-' | '_' | '.') {
            out.push(ch);
        } else {
            out.push('_');
        }
    }
    if out.is_empty() { "acacia".to_string() } else { out }
}

/// Every `acacia-binary` encode or decode failure is invalid persistence data.
pub(crate) fn from_binary_error(error: BinaryError) -> PersistenceError {
    PersistenceError::InvalidData(error.to_string())
}

pub(crate) fn invalid(message: impl Into<String>) -> PersistenceError {
    PersistenceError::InvalidData(message.into())
}

/// Read a document's four-byte magic and reject any other tag.
pub(crate) fn expect_magic(input: &[u8], pos: &mut usize, magic: &[u8; 4]) -> Result<(), PersistenceError> {
    if read_bytes(input, pos, magic.len()).map_err(from_binary_error)? == magic {
        Ok(())
    } else {
        Err(invalid("persistence document has invalid magic"))
    }
}

/// Reject bytes left over after a complete document.
pub(crate) fn expect_end(input: &[u8], pos: usize) -> Result<(), PersistenceError> {
    if pos == input.len() {
        Ok(())
    } else {
        Err(invalid("persistence document has trailing bytes"))
    }
}

pub trait PersistenceBackend: Send + Sync {
    fn read(&self, key: &str) -> Result<Option<Vec<u8>>, PersistenceError>;
    fn write(&self, key: &str, data: &[u8]) -> Result<(), PersistenceError>;
    fn delete(&self, key: &str) -> Result<(), PersistenceError>;
    fn list_keys(&self, prefix: &str) -> Result<Vec<String>, PersistenceError>;
}

#[derive(Default)]
struct AutoSaveState {
    config: Option<RawAutoSaveConfig>,
    elapsed: f32,
    in_flight: Option<SaveTask<()>>,
}

pub struct SaveSystem {
    backend: Arc<dyn PersistenceBackend>,
    max_save_slots: u32,
    registry: PersistenceRegistry,
    auto_save: Arc<Mutex<AutoSaveState>>,
    worker: Arc<Worker>,
    options: Options,
}

impl Clone for SaveSystem {
    fn clone(&self) -> Self {
        Self {
            backend: self.backend.clone(),
            max_save_slots: self.max_save_slots,
            registry: self.registry.clone(),
            auto_save: self.auto_save.clone(),
            worker: self.worker.clone(),
            options: self.options.clone(),
        }
    }
}

impl Resource for SaveSystem {}

impl SaveSystem {
    /// Build a store over `backend`. Its options document is read here, once.
    pub fn new(backend: impl PersistenceBackend + 'static, max_save_slots: u32) -> Self {
        Self::with_worker(backend, max_save_slots, Worker::new(Runner::platform()))
    }

    fn with_worker(backend: impl PersistenceBackend + 'static, max_save_slots: u32, worker: Worker) -> Self {
        let backend: Arc<dyn PersistenceBackend> = Arc::new(backend);
        let worker = Arc::new(worker);
        Self {
            options: Options::load(backend.clone(), worker.clone()),
            backend,
            max_save_slots,
            registry: PersistenceRegistry::new(),
            auto_save: Arc::new(Mutex::new(AutoSaveState::default())),
            worker,
        }
    }

    pub fn filesystem(root: impl Into<PathBuf>, max_save_slots: u32) -> Self {
        Self::new(FilesystemBackend::new(root), max_save_slots)
    }

    pub fn desktop(app_name: &str, max_save_slots: u32) -> Result<Self, PersistenceError> {
        Ok(Self::new(FilesystemBackend::for_app(app_name)?, max_save_slots))
    }

    pub fn desktop_with_protection(
        app_name: &str,
        max_save_slots: u32,
        protection: PersistenceProtection,
    ) -> Result<Self, PersistenceError> {
        Ok(Self::new(
            ProtectedBackend::new(FilesystemBackend::for_app(app_name)?, protection),
            max_save_slots,
        ))
    }

    #[cfg(target_arch = "wasm32")]
    pub fn browser(app_name: &str, max_save_slots: u32) -> Self {
        Self::new(LocalStorageBackend::for_app(app_name), max_save_slots)
    }

    pub fn max_save_slots(&self) -> u32 {
        self.max_save_slots
    }

    /// The store's [`Options`]. Every call returns a clone sharing one cache,
    /// whose writes run on this store's worker.
    pub fn options(&self) -> Options {
        self.options.clone()
    }

    /// Return a clone of this save system's shared [`PersistenceRegistry`].
    pub fn persistence_registry(&self) -> PersistenceRegistry {
        self.registry.clone()
    }

    /// Register `T` in this save system's [`PersistenceRegistry`].
    pub fn register<T: TreeObject>(&self) -> Result<(), PersistenceError> {
        self.registry
            .register_save::<T>(PersistenceRegistry::schema_for::<T>(None))
    }

    fn save_slot_key(&self, slot_index: u32) -> Result<String, PersistenceError> {
        if slot_index >= self.max_save_slots {
            return Err(PersistenceError::InvalidSlot {
                slot_index,
                max_save_slots: self.max_save_slots,
            });
        }

        Ok(format!("saves/slot_{slot_index}.bin"))
    }

    /// Encode and write a typed save value into `slot_index`.
    pub fn write<T: TreeObject>(
        &self,
        slot_index: u32,
        data: &mut T,
        metadata: Option<&SaveMetadata>,
    ) -> Result<(), PersistenceError> {
        let bytes = acacia_tree::write(data)?;
        let pairs = match metadata {
            Some(metadata) => metadata.to_pairs()?,
            None => BTreeMap::new(),
        };
        self.write_raw(slot_index, bytes, pairs).map(drop)
    }

    /// Read and decode a typed save value from `slot_index` using Strict mode.
    pub fn read<T: TreeObject>(&self, slot_index: u32) -> Result<SaveReadResult<T>, PersistenceError> {
        let Some(document) = self.read_raw(slot_index)? else {
            return Ok(SaveReadResult::missing());
        };
        let value = acacia_tree::read(&document.data, LoadMode::Strict)?;
        Ok(SaveReadResult::found(value, document.schema_version))
    }

    /// Read a typed save value from `slot_index`, or return `T::default()` if the slot is empty.
    pub fn read_or_default<T: TreeObject>(&self, slot_index: u32) -> Result<T, PersistenceError> {
        let result = self.read::<T>(slot_index)?;
        Ok(result.data.unwrap_or_default())
    }

    /// Report whether save storage can currently be listed and accessed.
    pub fn get_storage_status(&self) -> SaveStorageStatus {
        match self.list_slots() {
            Ok(_) => SaveStorageStatus::available(),
            Err(error) => SaveStorageStatus::unavailable(error.to_string()),
        }
    }

    /// Configure or disable periodic automatic saves of `T`.
    pub fn configure_auto_save<T: TreeObject + Send + 'static>(
        &self,
        config: Option<AutoSaveConfig<T>>,
    ) -> Result<(), PersistenceError> {
        let Some(config) = config else {
            return self.configure_auto_save_raw(None);
        };
        self.register::<T>()?;
        let mut data_factory = config.data_factory;
        let mut metadata_factory = config.metadata_factory;
        let raw = RawAutoSaveConfig {
            slot_index: config.slot_index,
            interval_seconds: config.interval_seconds,
            payload_factory: Box::new(move || {
                let mut value = (data_factory)();
                let bytes = acacia_tree::write(&mut value)?;
                let pairs = match metadata_factory.as_mut().and_then(|factory| (factory)()) {
                    Some(metadata) => metadata.to_pairs()?,
                    None => BTreeMap::new(),
                };
                Ok((bytes, pairs))
            }),
        };
        self.configure_auto_save_raw(Some(raw))
    }

    /// Configure or disable periodic automatic saves from a type-erased config.
    pub fn configure_auto_save_raw(&self, config: Option<RawAutoSaveConfig>) -> Result<(), PersistenceError> {
        if let Some(config) = &config {
            let _ = self.save_slot_key(config.slot_index)?;
            if !config.interval_seconds.is_finite() || config.interval_seconds <= 0.0 {
                return Err(PersistenceError::InvalidArgument(
                    "auto-save interval must be finite and greater than zero".to_owned(),
                ));
            }
        }
        let mut state = self
            .auto_save
            .lock()
            .map_err(|_| PersistenceError::InvalidData("auto-save state lock poisoned".to_owned()))?;
        state.config = config;
        state.elapsed = 0.0;
        Ok(())
    }

    /// Advance the auto-save timer by `delta_seconds`, dispatching an async
    /// write when the interval elapses. Returns `Ok(true)` if a write started.
    pub fn tick_auto_save(&self, delta_seconds: f32) -> Result<bool, PersistenceError> {
        if !delta_seconds.is_finite() || delta_seconds < 0.0 {
            return Err(PersistenceError::InvalidArgument(
                "auto-save delta_seconds must be finite and not negative".to_owned(),
            ));
        }
        let mut config = {
            let mut state = self
                .auto_save
                .lock()
                .map_err(|_| PersistenceError::InvalidData("auto-save state lock poisoned".to_owned()))?;
            if let Some(task) = state.in_flight.take() {
                if !task.is_done() {
                    state.in_flight = Some(task);
                    return Ok(false);
                }
                let _ = task.try_take();
            }
            let Some(interval_seconds) = state.config.as_ref().map(|config| config.interval_seconds) else {
                return Ok(false);
            };
            state.elapsed += delta_seconds;
            if state.elapsed < interval_seconds {
                return Ok(false);
            }
            state.elapsed = 0.0;
            state.config.take()
        };

        let Some(mut active) = config.take() else {
            return Ok(false);
        };
        let payload = (active.payload_factory)();
        let slot_index = active.slot_index;

        let task = match payload {
            Ok((bytes, pairs)) => self.write_raw_async(slot_index, bytes, pairs),
            Err(err) => Err(err),
        };

        let mut state = self
            .auto_save
            .lock()
            .map_err(|_| PersistenceError::InvalidData("auto-save state lock poisoned".to_owned()))?;
        if state.config.is_none() {
            state.config = Some(active);
        }
        let task = task?;
        state.in_flight = Some(task);
        Ok(true)
    }

    /// Wait until every async operation started before this call has
    /// finished, options writes among them, or until `timeout` passes.
    /// Operations run one at a time in the order they started, so this waits
    /// for the last one.
    pub fn flush(&self, timeout: Duration) -> Result<(), PersistenceError> {
        self.worker.flush(timeout)
    }

    /// Take the errors of the async writes and deletes that failed since the
    /// last call, options writes among them, oldest first, whether or not
    /// anyone took their tasks. The store keeps the latest 64.
    pub fn take_failed_writes(&self) -> Vec<PersistenceError> {
        self.worker.take_failed_writes()
    }

    /// Asynchronously write raw encoded bytes into `slot_index`.
    pub fn write_raw_async(
        &self,
        slot_index: u32,
        data: Vec<u8>,
        metadata: BTreeMap<String, String>,
    ) -> Result<SaveTask<()>, PersistenceError> {
        let _ = self.save_slot_key(slot_index)?;
        let saves = self.clone();
        Ok(self.worker.submit(Operation::Write, move || {
            saves.write_raw(slot_index, data, metadata).map(drop)
        }))
    }

    /// Asynchronously read raw save document bytes from `slot_index`.
    pub fn read_raw_async(&self, slot_index: u32) -> Result<SaveTask<Option<SaveDocument>>, PersistenceError> {
        let _ = self.save_slot_key(slot_index)?;
        let saves = self.clone();
        Ok(self.worker.submit(Operation::Read, move || saves.read_raw(slot_index)))
    }

    /// Asynchronously encode and write a typed save value into `slot_index`.
    pub fn write_async<T: TreeObject>(
        &self,
        slot_index: u32,
        data: &mut T,
        metadata: Option<&SaveMetadata>,
    ) -> Result<SaveTask<()>, PersistenceError> {
        let _ = self.save_slot_key(slot_index)?;
        let bytes = acacia_tree::write(data)?;
        let pairs = match metadata {
            Some(metadata) => metadata.to_pairs()?,
            None => BTreeMap::new(),
        };
        self.write_raw_async(slot_index, bytes, pairs)
    }

    /// Asynchronously read and decode a typed save value from `slot_index`.
    pub fn read_async<T: TreeObject + Send + 'static>(
        &self,
        slot_index: u32,
    ) -> Result<SaveTask<SaveReadResult<T>>, PersistenceError> {
        Ok(self.read_raw_async(slot_index)?.map(|document| match document {
            None => Ok(SaveReadResult::missing()),
            Some(doc) => {
                let value = acacia_tree::read(&doc.data, LoadMode::Strict)?;
                Ok(SaveReadResult::found(value, doc.schema_version))
            }
        }))
    }

    /// Asynchronously read a typed save value from `slot_index`, or `T::default()` if empty.
    pub fn read_or_default_async<T: TreeObject + Send + 'static>(
        &self,
        slot_index: u32,
    ) -> Result<SaveTask<T>, PersistenceError> {
        Ok(self
            .read_async::<T>(slot_index)?
            .map(|result| Ok(result.data.unwrap_or_default())))
    }

    /// Asynchronously list every occupied save slot in slot order.
    pub fn list_slots_async(&self) -> Result<SaveTask<Vec<SaveSlotInfo>>, PersistenceError> {
        let saves = self.clone();
        Ok(self.worker.submit(Operation::Read, move || saves.list_slots()))
    }

    /// Asynchronously check whether `slot_index` holds a save.
    pub fn exists_async(&self, slot_index: u32) -> Result<SaveTask<bool>, PersistenceError> {
        let _ = self.save_slot_key(slot_index)?;
        let saves = self.clone();
        Ok(self.worker.submit(Operation::Read, move || saves.exists(slot_index)))
    }

    /// Asynchronously delete the save in `slot_index`.
    pub fn delete_slot_async(&self, slot_index: u32) -> Result<SaveTask<()>, PersistenceError> {
        let _ = self.save_slot_key(slot_index)?;
        let saves = self.clone();
        Ok(self
            .worker
            .submit(Operation::Write, move || saves.delete_slot(slot_index)))
    }

    pub fn write_raw(
        &self,
        slot_index: u32,
        data: Vec<u8>,
        metadata: BTreeMap<String, String>,
    ) -> Result<SaveSlotInfo, PersistenceError> {
        saves::write_save(self, slot_index, data, metadata)
    }

    pub fn read_raw(&self, slot_index: u32) -> Result<Option<SaveDocument>, PersistenceError> {
        saves::read_save(self, slot_index)
    }

    pub fn exists(&self, slot_index: u32) -> Result<bool, PersistenceError> {
        let key = self.save_slot_key(slot_index)?;
        self.backend.read(&key).map(|data| data.is_some())
    }

    pub fn delete_slot(&self, slot_index: u32) -> Result<(), PersistenceError> {
        let key = self.save_slot_key(slot_index)?;
        self.backend.delete(&key)
    }

    pub fn list_slots(&self) -> Result<Vec<SaveSlotInfo>, PersistenceError> {
        saves::list_save_slots(self)
    }

    fn backend(&self) -> &dyn PersistenceBackend {
        self.backend.as_ref()
    }
}
