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

use acacia_binary::{BinaryError, binary_io::read_bytes};
use acacia_core::engine::save_read_result;
use acacia_core::{PersistenceError, RawAutoSaveConfig, Resource, validate_slot_name};
use acacia_tree::{LoadMode, TreeObject};
use std::path::{Component, Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;
use worker::{Operation, Runner, Worker};

pub use acacia_core::{
    AutoSaveConfig, OptionsChangedHandle, PersistenceFieldSchema, PersistenceTypeSchema, SaveDocument, SaveMetadata,
    SavePayload, SaveReadResult, SaveSlotInfo, SaveStorageAvailability, SaveStorageStatus, SaveTask, SaveThumbnail,
};
pub use backend_console::{ConsolePersistenceProvider, ConsoleSdkBackend};
pub use backend_fs::FilesystemBackend;
#[cfg(target_arch = "wasm32")]
pub use backend_local_storage::LocalStorageBackend;
pub use backend_protected::{PersistenceEncryption, PersistenceIntegrity, PersistenceProtection, ProtectedBackend};
pub use options::{Options, OptionsDocument, OptionsEntry};
pub use registry::PersistenceRegistry;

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

/// Key prefix used by browser `localStorage` for `app_name`.
pub fn browser_storage_prefix(app_name: &str) -> String {
    format!("acacia:{}:", sanitize_app_name(app_name))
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
    in_flight: Option<AutoSaveWrite>,
    /// Counts the configurations, so a tick knows whether one came while its
    /// callbacks ran and a write's end reaches only the config that started it.
    generation: u64,
}

/// The write an auto-save started, under the configuration of `generation`.
struct AutoSaveWrite {
    task: SaveTask<()>,
    generation: u64,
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

    /// Encode and write a typed save value into `slot`, recording `T::VERSION`
    /// as its data version.
    pub fn write<T: TreeObject>(
        &self,
        slot: &str,
        data: &mut T,
        metadata: Option<&SaveMetadata>,
    ) -> Result<(), PersistenceError> {
        let payload = SavePayload::new(acacia_tree::write(data)?, T::VERSION, metadata)?;
        self.write_raw(slot, payload).map(drop)
    }

    /// Read and decode the typed save in `slot` using Strict mode, or `None`
    /// when the slot is empty.
    pub fn read<T: TreeObject>(&self, slot: &str) -> Result<Option<SaveReadResult<T>>, PersistenceError> {
        let Some(document) = self.read_raw(slot)? else {
            return Ok(None);
        };
        let value = acacia_tree::read(&document.data, LoadMode::Strict)?;
        Ok(Some(save_read_result(value, document.data_version)))
    }

    /// Read a typed save value from `slot`, or return `T::default()` if the slot is empty.
    pub fn read_or_default<T: TreeObject>(&self, slot: &str) -> Result<T, PersistenceError> {
        Ok(self.read(slot)?.map(|save| save.data).unwrap_or_default())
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
            slot: config.slot,
            interval_seconds: config.interval_seconds,
            payload_factory: Box::new(move || {
                let mut value = (data_factory)()?;
                let metadata = metadata_factory.as_mut().and_then(|factory| (factory)());
                SavePayload::new(acacia_tree::write(&mut value)?, T::VERSION, metadata.as_ref())
            }),
            on_started: config.on_started,
            on_completed: config.on_completed,
            on_failed: config.on_failed,
        };
        self.configure_auto_save_raw(Some(raw))
    }

    /// Configure or disable periodic automatic saves from a type-erased config.
    pub fn configure_auto_save_raw(&self, config: Option<RawAutoSaveConfig>) -> Result<(), PersistenceError> {
        if let Some(config) = &config {
            validate_slot_name(&config.slot)?;
            if !config.interval_seconds.is_finite() || config.interval_seconds <= 0.0 {
                return Err(PersistenceError::InvalidArgument(
                    "auto-save interval must be finite and greater than zero".to_owned(),
                ));
            }
        }
        let mut state = self.lock_auto_save()?;
        state.config = config;
        state.elapsed = 0.0;
        state.generation = state.generation.wrapping_add(1);
        Ok(())
    }

    /// Advance the auto-save timer by `delta_seconds`, dispatching an async
    /// write when the interval elapses. Returns `Ok(true)` if a write started.
    ///
    /// The configured callbacks run here, on the caller: `on_started` before
    /// the payload is built, and `on_completed` or `on_failed` on the first
    /// tick after the write ends, or at once when building or starting it
    /// fails. While a write runs, time does not count toward the next one.
    pub fn tick_auto_save(&self, delta_seconds: f32) -> Result<bool, PersistenceError> {
        if !delta_seconds.is_finite() || delta_seconds < 0.0 {
            return Err(PersistenceError::InvalidArgument(
                "auto-save delta_seconds must be finite and not negative".to_owned(),
            ));
        }
        let (ended, due, generation, config) = {
            let mut state = self.lock_auto_save()?;
            let ended = match state.in_flight.take() {
                Some(write) => match write.task.try_take() {
                    Ok(result) => (write.generation == state.generation).then_some(result),
                    Err(task) => {
                        state.in_flight = Some(AutoSaveWrite {
                            task,
                            generation: write.generation,
                        });
                        return Ok(false);
                    }
                },
                None => None,
            };
            let Some(interval_seconds) = state.config.as_ref().map(|config| config.interval_seconds) else {
                return Ok(false);
            };
            state.elapsed += delta_seconds;
            let due = state.elapsed >= interval_seconds;
            if due {
                state.elapsed = 0.0;
            }
            if ended.is_none() && !due {
                return Ok(false);
            }
            (ended, due, state.generation, state.config.take())
        };
        let Some(mut active) = config else {
            return Ok(false);
        };

        match ended {
            Some(Ok(())) => {
                if let Some(on_completed) = active.on_completed.as_mut() {
                    on_completed();
                }
            }
            Some(Err(error)) => {
                if let Some(on_failed) = active.on_failed.as_mut() {
                    on_failed(&error);
                }
            }
            None => {}
        }
        let still_configured = due && self.lock_auto_save()?.generation == generation;
        let started = still_configured.then(|| {
            if let Some(on_started) = active.on_started.as_mut() {
                on_started();
            }
            let task = (active.payload_factory)().and_then(|payload| self.write_raw_async(&active.slot, payload));
            if let (Err(error), Some(on_failed)) = (&task, active.on_failed.as_mut()) {
                on_failed(error);
            }
            task
        });

        let mut state = self.lock_auto_save()?;
        if state.generation == generation {
            state.config = Some(active);
        }
        let Some(task) = started else {
            return Ok(false);
        };
        state.in_flight = Some(AutoSaveWrite {
            task: task?,
            generation,
        });
        Ok(true)
    }

    fn lock_auto_save(&self) -> Result<std::sync::MutexGuard<'_, AutoSaveState>, PersistenceError> {
        self.auto_save
            .lock()
            .map_err(|_| PersistenceError::InvalidData("auto-save state lock poisoned".to_owned()))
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

    /// Asynchronously write `payload` into `slot`.
    pub fn write_raw_async(&self, slot: &str, payload: SavePayload) -> Result<SaveTask<()>, PersistenceError> {
        validate_slot_name(slot)?;
        let saves = self.clone();
        let slot = slot.to_owned();
        Ok(self
            .worker
            .submit(Operation::Write, move || saves.write_raw(&slot, payload).map(drop)))
    }

    /// Asynchronously read the raw save document in `slot`.
    pub fn read_raw_async(&self, slot: &str) -> Result<SaveTask<Option<SaveDocument>>, PersistenceError> {
        validate_slot_name(slot)?;
        let saves = self.clone();
        let slot = slot.to_owned();
        Ok(self.worker.submit(Operation::Read, move || saves.read_raw(&slot)))
    }

    /// Asynchronously encode and write a typed save value into `slot`.
    pub fn write_async<T: TreeObject>(
        &self,
        slot: &str,
        data: &mut T,
        metadata: Option<&SaveMetadata>,
    ) -> Result<SaveTask<()>, PersistenceError> {
        validate_slot_name(slot)?;
        let payload = SavePayload::new(acacia_tree::write(data)?, T::VERSION, metadata)?;
        self.write_raw_async(slot, payload)
    }

    /// Asynchronously read and decode the typed save in `slot`, or `None` when
    /// the slot is empty.
    pub fn read_async<T: TreeObject + Send + 'static>(
        &self,
        slot: &str,
    ) -> Result<SaveTask<Option<SaveReadResult<T>>>, PersistenceError> {
        Ok(self.read_raw_async(slot)?.map(|document| match document {
            None => Ok(None),
            Some(doc) => {
                let value = acacia_tree::read(&doc.data, LoadMode::Strict)?;
                Ok(Some(save_read_result(value, doc.data_version)))
            }
        }))
    }

    /// Asynchronously read a typed save value from `slot`, or `T::default()` if empty.
    pub fn read_or_default_async<T: TreeObject + Send + 'static>(
        &self,
        slot: &str,
    ) -> Result<SaveTask<T>, PersistenceError> {
        Ok(self
            .read_async::<T>(slot)?
            .map(|found| Ok(found.map(|save| save.data).unwrap_or_default())))
    }

    /// Asynchronously list every occupied save slot in name order.
    pub fn list_slots_async(&self) -> Result<SaveTask<Vec<SaveSlotInfo>>, PersistenceError> {
        let saves = self.clone();
        Ok(self.worker.submit(Operation::Read, move || saves.list_slots()))
    }

    /// Asynchronously check whether `slot` holds a save.
    pub fn exists_async(&self, slot: &str) -> Result<SaveTask<bool>, PersistenceError> {
        validate_slot_name(slot)?;
        let saves = self.clone();
        let slot = slot.to_owned();
        Ok(self.worker.submit(Operation::Read, move || saves.exists(&slot)))
    }

    /// Asynchronously delete the save in `slot`.
    pub fn delete_slot_async(&self, slot: &str) -> Result<SaveTask<()>, PersistenceError> {
        validate_slot_name(slot)?;
        let saves = self.clone();
        let slot = slot.to_owned();
        Ok(self.worker.submit(Operation::Write, move || saves.delete_slot(&slot)))
    }

    /// Write `payload` into `slot`. A slot the store does not hold yet is
    /// refused once the store keeps `max_save_slots` slots.
    pub fn write_raw(&self, slot: &str, payload: SavePayload) -> Result<SaveSlotInfo, PersistenceError> {
        saves::write_save(self, slot, payload)
    }

    /// The raw save document in `slot`, or `None` when the slot is empty.
    pub fn read_raw(&self, slot: &str) -> Result<Option<SaveDocument>, PersistenceError> {
        saves::read_save(self, slot)
    }

    pub fn exists(&self, slot: &str) -> Result<bool, PersistenceError> {
        let key = saves::slot_key(slot)?;
        self.backend.read(&key).map(|data| data.is_some())
    }

    pub fn delete_slot(&self, slot: &str) -> Result<(), PersistenceError> {
        let key = saves::slot_key(slot)?;
        self.backend.delete(&key)
    }

    /// Every occupied slot, in name order.
    pub fn list_slots(&self) -> Result<Vec<SaveSlotInfo>, PersistenceError> {
        saves::list_save_slots(self)
    }

    fn backend(&self) -> &dyn PersistenceBackend {
        self.backend.as_ref()
    }
}
