//! Save slots for Rust scripts: the managed `SaveSystem`'s calls, on the same
//! store.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use acacia_core::{
    AutoSaveConfig, PersistenceFieldSchema, PersistenceTypeSchema, RawAutoSaveConfig, SaveMetadata, SaveReadResult,
    SaveSlotInfo, SaveStorageStatus, SaveTask,
};

use acacia_tree::{LoadMode, TreeObject};

use super::{MetadataPairs, PersistenceError, ReachedStore};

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
/// the same type name.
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

    /// Write `data` into `slot_index` with optional `metadata`. Writing runs
    /// the type's before-save hook, hence `&mut`.
    pub fn write<T: TreeObject>(
        &self,
        slot_index: u32,
        data: &mut T,
        metadata: Option<&SaveMetadata>,
    ) -> Result<(), PersistenceError> {
        let bytes = acacia_tree::write(data)?;
        let pairs = metadata_pairs(metadata)?;
        self.store.get()?.write_save(slot_index, bytes, pairs)
    }

    /// Read the save in `slot_index`, returning [`SaveReadResult::missing`] when
    /// the slot is empty.
    ///
    /// The read is Strict: a stored key the type no longer has, a value of the
    /// wrong type, or an unknown enum name fails with its path, and a missing
    /// key keeps the default.
    pub fn read<T: TreeObject>(&self, slot_index: u32) -> Result<SaveReadResult<T>, PersistenceError> {
        let Some(stored) = self.store.get()?.read_save(slot_index)? else {
            return Ok(SaveReadResult::missing());
        };
        let value = acacia_tree::read(&stored.data, LoadMode::Strict)?;
        Ok(SaveReadResult::found(value, stored.schema_version))
    }

    /// The save in `slot_index`, or `T::default()` when the slot is empty.
    pub fn read_or_default<T: TreeObject>(&self, slot_index: u32) -> Result<T, PersistenceError> {
        Ok(self.read(slot_index)?.data.unwrap_or_default())
    }

    /// Whether `slot_index` holds a save.
    pub fn exists(&self, slot_index: u32) -> Result<bool, PersistenceError> {
        self.store.get()?.save_exists(slot_index)
    }

    /// Delete the save in `slot_index`.
    pub fn delete_slot(&self, slot_index: u32) -> Result<(), PersistenceError> {
        self.store.get()?.delete_slot(slot_index)
    }

    /// Every occupied slot, in slot order.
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
        self.store.get()?.configure_auto_save(Some(raw))
    }

    /// Asynchronously write `data` into `slot_index` with optional `metadata`.
    pub fn write_async<T: TreeObject>(
        &self,
        slot_index: u32,
        data: &mut T,
        metadata: Option<&SaveMetadata>,
    ) -> Result<SaveTask<()>, PersistenceError> {
        let bytes = acacia_tree::write(data)?;
        let pairs = metadata_pairs(metadata)?;
        self.store.get()?.write_save_async(slot_index, bytes, pairs)
    }

    /// Asynchronously read the save in `slot_index`.
    pub fn read_async<T: TreeObject + Send + 'static>(
        &self,
        slot_index: u32,
    ) -> Result<SaveTask<SaveReadResult<T>>, PersistenceError> {
        Ok(self
            .store
            .get()?
            .read_save_async(slot_index)?
            .map(|document| match document {
                None => Ok(SaveReadResult::missing()),
                Some(doc) => {
                    let value = acacia_tree::read(&doc.data, LoadMode::Strict)?;
                    Ok(SaveReadResult::found(value, doc.schema_version))
                }
            }))
    }

    /// Asynchronously read the save in `slot_index`, or `T::default()` if empty.
    pub fn read_or_default_async<T: TreeObject + Send + 'static>(
        &self,
        slot_index: u32,
    ) -> Result<SaveTask<T>, PersistenceError> {
        Ok(self
            .read_async::<T>(slot_index)?
            .map(|result| Ok(result.data.unwrap_or_default())))
    }

    /// Asynchronously list every occupied save slot, in slot order.
    pub fn list_slots_async(&self) -> Result<SaveTask<Vec<SaveSlotInfo>>, PersistenceError> {
        self.store.get()?.list_slots_async()
    }

    /// Asynchronously check whether `slot_index` holds a save.
    pub fn exists_async(&self, slot_index: u32) -> Result<SaveTask<bool>, PersistenceError> {
        self.store.get()?.exists_async(slot_index)
    }

    /// Asynchronously delete the save in `slot_index`.
    pub fn delete_slot_async(&self, slot_index: u32) -> Result<SaveTask<()>, PersistenceError> {
        self.store.get()?.delete_slot_async(slot_index)
    }
}

/// The stored pairs of `metadata`, validated; none when there is none.
fn metadata_pairs(metadata: Option<&SaveMetadata>) -> Result<MetadataPairs, PersistenceError> {
    match metadata {
        Some(metadata) => metadata.to_pairs(),
        None => Ok(BTreeMap::new()),
    }
}
