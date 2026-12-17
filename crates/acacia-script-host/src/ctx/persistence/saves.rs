//! Save slots for Rust scripts: the managed `SaveSystem`'s calls, on the same
//! store.

use alloc::boxed::Box;
use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use acacia_core::{
    AutoSaveConfig, PersistenceFieldSchema, PersistenceTypeSchema, RawAutoSaveConfig, SaveDocument, SaveMetadata,
    SaveReadResult, SaveSlotInfo, SaveStorageStatus, SaveTask,
};
use acacia_ecs::World;

use acacia_tree::{LoadMode, TreeObject};

use super::{PersistenceError, PersistenceSeam};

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
pub struct SaveSystem<'a> {
    seam: PersistenceSeam,
    world: &'a World,
}

impl<'a> SaveSystem<'a> {
    pub(super) fn new(seam: PersistenceSeam, world: &'a World) -> Self {
        Self { seam, world }
    }

    /// Register `T` in the world's persistence schema registry.
    pub fn register<T: TreeObject>(&self) -> Result<(), PersistenceError> {
        self.seam.register_save_schema(self.world, save_schema_for::<T>())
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
        let pairs = match metadata {
            Some(metadata) => metadata.to_pairs()?,
            None => BTreeMap::new(),
        };
        self.seam.write_save(self.world, slot_index, &bytes, &pairs)
    }

    /// Read the save in `slot_index`, returning [`SaveReadResult::missing`] when
    /// the slot is empty.
    ///
    /// The read is Strict: a stored key the type no longer has, a value of the
    /// wrong type, or an unknown enum name fails with its path, and a missing
    /// key keeps the default.
    pub fn read<T: TreeObject>(&self, slot_index: u32) -> Result<SaveReadResult<T>, PersistenceError> {
        let mut stored = SaveDocument::default();
        if !self.seam.read_save(self.world, slot_index, &mut stored)? {
            return Ok(SaveReadResult::missing());
        }
        let value = acacia_tree::read(&stored.data, LoadMode::Strict)?;
        Ok(SaveReadResult::found(value, stored.schema_version))
    }

    /// The save in `slot_index`, or `T::default()` when the slot is empty.
    pub fn read_or_default<T: TreeObject>(&self, slot_index: u32) -> Result<T, PersistenceError> {
        Ok(self.read(slot_index)?.data.unwrap_or_default())
    }

    /// Whether `slot_index` holds a save.
    pub fn exists(&self, slot_index: u32) -> Result<bool, PersistenceError> {
        self.seam.save_exists(self.world, slot_index)
    }

    /// Delete the save in `slot_index`.
    pub fn delete_slot(&self, slot_index: u32) -> Result<(), PersistenceError> {
        self.seam.delete_slot(self.world, slot_index)
    }

    /// Every occupied slot, in slot order.
    pub fn list_slots(&self) -> Result<Vec<SaveSlotInfo>, PersistenceError> {
        let mut slots = Vec::new();
        self.seam.list_slots(self.world, &mut slots)?;
        Ok(slots)
    }

    /// Report whether save storage is currently available.
    pub fn get_storage_status(&self) -> SaveStorageStatus {
        self.seam.get_storage_status(self.world)
    }

    /// Configure or disable periodic automatic saves of `T`.
    pub fn configure_auto_save<T: TreeObject + Send + 'static>(
        &self,
        config: Option<AutoSaveConfig<T>>,
    ) -> Result<(), PersistenceError> {
        let Some(config) = config else {
            return self.seam.configure_auto_save(self.world, None);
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
        self.seam.configure_auto_save(self.world, Some(raw))
    }

    /// Asynchronously write `data` into `slot_index` with optional `metadata`.
    pub fn write_async<T: TreeObject>(
        &self,
        slot_index: u32,
        data: &mut T,
        metadata: Option<&SaveMetadata>,
    ) -> Result<SaveTask<()>, PersistenceError> {
        let bytes = acacia_tree::write(data)?;
        let pairs = match metadata {
            Some(metadata) => metadata.to_pairs()?,
            None => BTreeMap::new(),
        };
        self.seam.write_save_async(self.world, slot_index, bytes, pairs)
    }

    /// Asynchronously read the save in `slot_index`.
    pub fn read_async<T: TreeObject + Send + 'static>(
        &self,
        slot_index: u32,
    ) -> Result<SaveTask<SaveReadResult<T>>, PersistenceError> {
        Ok(self
            .seam
            .read_save_async(self.world, slot_index)?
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
        self.seam.list_slots_async(self.world)
    }

    /// Asynchronously check whether `slot_index` holds a save.
    pub fn exists_async(&self, slot_index: u32) -> Result<SaveTask<bool>, PersistenceError> {
        self.seam.exists_async(self.world, slot_index)
    }

    /// Asynchronously delete the save in `slot_index`.
    pub fn delete_slot_async(&self, slot_index: u32) -> Result<SaveTask<()>, PersistenceError> {
        self.seam.delete_slot_async(self.world, slot_index)
    }
}
