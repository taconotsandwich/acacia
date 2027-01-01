//! Save slots for Rust scripts: the managed `SaveSystem`'s calls, on the same
//! store.

use alloc::boxed::Box;
use alloc::vec::Vec;

use acacia_core::engine::save_read_result;
use acacia_core::{
    AutoSaveConfig, PersistenceFieldSchema, PersistenceTypeSchema, RawAutoSaveConfig, SaveMetadata, SavePayload,
    SaveReadResult, SaveSlotInfo, SaveStorageStatus, SaveTask,
};

use acacia_tree::{LoadMode, TreeObject};

use super::{PersistenceError, ReachedStore};

fn save_schema_for<T: TreeObject>() -> PersistenceTypeSchema {
    let fields = T::FIELDS
        .iter()
        .map(|(name, type_name)| PersistenceFieldSchema::new(*name, *type_name))
        .collect();
    PersistenceTypeSchema::new(T::NAME, T::SIMPLE_NAME, None, fields)
}

/// The save slots of the world's persistence store, from
/// [`ScriptCtx::save_system`](crate::ctx::ScriptCtx::save_system).
///
/// A save is the value tree its [`TreeObject`] writes, in the store the managed
/// `SaveSystem` writes, so a slot one language writes reads in the other under
/// the same type name. A slot is named: 1 to 64 characters of `a`-`z`, `0`-`9`,
/// `-` and `_`.
///
/// The handle holds the store, not the world: clone it and use it on any
/// thread. The `_async` calls run on the store's one worker in the order they
/// started, whichever thread started them. The other calls run on the calling
/// thread, outside that order.
#[derive(Clone)]
pub struct SaveSystem {
    store: ReachedStore,
}

impl SaveSystem {
    pub(super) fn new(store: ReachedStore) -> Self {
        Self { store }
    }

    /// Register `T` in the world's persistence schema registry.
    pub fn register<T: TreeObject>(&self) -> Result<(), PersistenceError> {
        self.store.get()?.register_save_schema(save_schema_for::<T>())
    }

    /// Write `data` into `slot` with optional `metadata`, recording
    /// `T::VERSION` as the slot's data version. Writing runs the type's
    /// before-save hook, hence `&mut`.
    pub fn write<T: TreeObject>(
        &self,
        slot: &str,
        data: &mut T,
        metadata: Option<&SaveMetadata>,
    ) -> Result<(), PersistenceError> {
        let payload = SavePayload::new(acacia_tree::write(data)?, T::VERSION, metadata)?;
        self.store.get()?.write_save(slot, payload)
    }

    /// Read the save in `slot`, or `None` when the slot is empty.
    ///
    /// The read is Strict: a stored key the type no longer has, a value of the
    /// wrong type, or an unknown enum name fails with its path, and a missing
    /// key keeps the default. An [`Upgradable`](acacia_tree::Upgradable) type
    /// brings a save its older version wrote up to date.
    pub fn read<T: TreeObject>(&self, slot: &str) -> Result<Option<SaveReadResult<T>>, PersistenceError> {
        let Some(stored) = self.store.get()?.read_save(slot)? else {
            return Ok(None);
        };
        let value = acacia_tree::read(&stored.data, LoadMode::Strict)?;
        Ok(Some(save_read_result(value, stored.data_version)))
    }

    /// The save in `slot`, or `T::default()` when the slot is empty.
    pub fn read_or_default<T: TreeObject>(&self, slot: &str) -> Result<T, PersistenceError> {
        Ok(self.read(slot)?.map(|save| save.data).unwrap_or_default())
    }

    /// Whether `slot` holds a save.
    pub fn exists(&self, slot: &str) -> Result<bool, PersistenceError> {
        self.store.get()?.save_exists(slot)
    }

    /// Delete the save in `slot`.
    pub fn delete_slot(&self, slot: &str) -> Result<(), PersistenceError> {
        self.store.get()?.delete_slot(slot)
    }

    /// Every occupied slot, in name order.
    pub fn list_slots(&self) -> Result<Vec<SaveSlotInfo>, PersistenceError> {
        self.store.get()?.list_slots()
    }

    /// Report whether save storage is currently available.
    pub fn get_storage_status(&self) -> SaveStorageStatus {
        self.store.storage_status()
    }

    /// Configure or disable periodic automatic saves of `T`.
    pub fn configure_auto_save<T: TreeObject + Send + 'static>(
        &self,
        config: Option<AutoSaveConfig<T>>,
    ) -> Result<(), PersistenceError> {
        let Some(config) = config else {
            return self.store.get()?.configure_auto_save(None);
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
        self.store.get()?.configure_auto_save(Some(raw))
    }

    /// Asynchronously write `data` into `slot` with optional `metadata`.
    pub fn write_async<T: TreeObject>(
        &self,
        slot: &str,
        data: &mut T,
        metadata: Option<&SaveMetadata>,
    ) -> Result<SaveTask<()>, PersistenceError> {
        let payload = SavePayload::new(acacia_tree::write(data)?, T::VERSION, metadata)?;
        self.store.get()?.write_save_async(slot, payload)
    }

    /// Asynchronously read the save in `slot`, or `None` when the slot is empty.
    pub fn read_async<T: TreeObject + Send + 'static>(
        &self,
        slot: &str,
    ) -> Result<SaveTask<Option<SaveReadResult<T>>>, PersistenceError> {
        Ok(self.store.get()?.read_save_async(slot)?.map(|document| match document {
            None => Ok(None),
            Some(doc) => {
                let value = acacia_tree::read(&doc.data, LoadMode::Strict)?;
                Ok(Some(save_read_result(value, doc.data_version)))
            }
        }))
    }

    /// Asynchronously read the save in `slot`, or `T::default()` if empty.
    pub fn read_or_default_async<T: TreeObject + Send + 'static>(
        &self,
        slot: &str,
    ) -> Result<SaveTask<T>, PersistenceError> {
        Ok(self
            .read_async::<T>(slot)?
            .map(|found| Ok(found.map(|save| save.data).unwrap_or_default())))
    }

    /// Asynchronously list every occupied save slot, in name order.
    pub fn list_slots_async(&self) -> Result<SaveTask<Vec<SaveSlotInfo>>, PersistenceError> {
        self.store.get()?.list_slots_async()
    }

    /// Asynchronously check whether `slot` holds a save.
    pub fn exists_async(&self, slot: &str) -> Result<SaveTask<bool>, PersistenceError> {
        self.store.get()?.exists_async(slot)
    }

    /// Asynchronously delete the save in `slot`.
    pub fn delete_slot_async(&self, slot: &str) -> Result<SaveTask<()>, PersistenceError> {
        self.store.get()?.delete_slot_async(slot)
    }
}
