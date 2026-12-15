//! Save slots for Rust scripts: the managed `SaveSystem`'s calls, on the same
//! store.

use alloc::collections::BTreeMap;
use alloc::vec::Vec;

use acacia_core::{SaveDocument, SaveMetadata, SaveReadResult, SaveSlotInfo};
use acacia_ecs::World;

use crate::tree::{self, LoadMode, TreeObject};

use super::{PersistenceError, PersistenceSeam};

/// The save slots of the world's persistence store, from
/// [`ScriptCtx::save_system`](crate::ScriptCtx::save_system).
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

    /// Write `data` into `slot_index` with optional `metadata`. Writing runs
    /// the type's before-save hook, hence `&mut`.
    pub fn write<T: TreeObject>(
        &self,
        slot_index: u32,
        data: &mut T,
        metadata: Option<&SaveMetadata>,
    ) -> Result<(), PersistenceError> {
        let bytes = tree::write(data)?;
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
        let value = tree::read(&stored.data, LoadMode::Strict)?;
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
}
