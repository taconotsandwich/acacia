//! Save slots for Rust scripts: the managed `SaveSystem`'s calls, on the same
//! store.

use alloc::collections::BTreeMap;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use acacia_core::{SaveDocument, SaveSlotInfo};
use acacia_ecs::World;

use crate::tree::{self, LoadMode, TreeObject};

use super::{PersistenceError, PersistenceSeam, require_name};

/// What a save records beside its value tree, as the managed `SaveMetadata`
/// does: free pairs, plus the play time and thumbnail a slot listing reads back.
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
    /// The pairs the store keeps, checked the way the managed metadata checks
    /// them.
    fn pairs(&self) -> Result<BTreeMap<String, String>, PersistenceError> {
        let mut pairs = BTreeMap::new();
        for (key, value) in &self.custom {
            require_name(key, "A save metadata key")?;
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
            require_name(path, "The save thumbnail path")?;
            pairs.insert(String::from("thumbnail_path"), path.clone());
        }
        Ok(pairs)
    }
}

/// The save slots of the world's persistence store, from
/// [`ScriptCtx::saves`](crate::ScriptCtx::saves).
///
/// A save is the value tree its [`TreeObject`] writes, in the store the managed
/// `SaveSystem` writes, so a slot one language writes reads in the other under
/// the same type name.
pub struct Saves<'a> {
    seam: PersistenceSeam,
    world: &'a World,
}

impl<'a> Saves<'a> {
    pub(super) fn new(seam: PersistenceSeam, world: &'a World) -> Self {
        Self { seam, world }
    }

    /// Write `data` into `slot` with `metadata`. Writing runs the type's
    /// before-save hook, hence `&mut`.
    pub fn write<T: TreeObject>(
        &self,
        slot: u32,
        data: &mut T,
        metadata: &SaveMetadata,
    ) -> Result<(), PersistenceError> {
        let bytes = tree::write(data)?;
        let pairs = metadata.pairs()?;
        self.seam.write_save(self.world, slot, &bytes, &pairs)
    }

    /// The save in `slot`, or `None` when the slot is empty.
    ///
    /// The read is Strict, as the managed `SaveSystem.Read`'s: a stored key the
    /// type no longer has, a value of the wrong type or an unknown enum name
    /// fails with its path, and a missing key keeps the default.
    pub fn read<T: TreeObject>(&self, slot: u32) -> Result<Option<T>, PersistenceError> {
        let mut stored = SaveDocument::default();
        if !self.seam.read_save(self.world, slot, &mut stored)? {
            return Ok(None);
        }
        Ok(Some(tree::read(&stored.data, LoadMode::Strict)?))
    }

    /// The save in `slot`, or `T::default()` when the slot is empty.
    pub fn read_or_default<T: TreeObject>(&self, slot: u32) -> Result<T, PersistenceError> {
        Ok(self.read(slot)?.unwrap_or_default())
    }

    /// Whether `slot` holds a save.
    pub fn exists(&self, slot: u32) -> Result<bool, PersistenceError> {
        self.seam.save_exists(self.world, slot)
    }

    /// Delete the save in `slot`.
    pub fn delete(&self, slot: u32) -> Result<(), PersistenceError> {
        self.seam.delete_save(self.world, slot)
    }

    /// Every occupied slot, in slot order.
    pub fn list(&self) -> Result<Vec<SaveSlotInfo>, PersistenceError> {
        let mut slots = Vec::new();
        self.seam.list_saves(self.world, &mut slots)?;
        Ok(slots)
    }
}
