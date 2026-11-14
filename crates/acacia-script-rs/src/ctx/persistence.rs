//! The persistence seam: save slots and options documents, reached through the
//! image that owns the world's persistence store.
//!
//! The managed `SaveSystem` and options stores write through the engine's
//! persistence manager. A Rust script reaches the same store through
//! [`PersistenceSeam`], carried by every [`ScriptSeams`](super::ScriptSeams) on
//! the same terms as [`AssetSeam`](super::AssetSeam): the image that links the
//! store (feature `persistence`) builds [`PersistenceSeam::local`] and hands it
//! to plugins, and a build with nothing to point at answers
//! [`PersistenceError::Unavailable`].
//!
//! The seam moves bytes only. What a save or an options document holds is the
//! value tree the script's `#[serializable]` type writes, the same bytes a
//! managed type of the same name writes.

use alloc::collections::BTreeMap;
use alloc::string::String;
use alloc::vec::Vec;

use acacia_ecs::World;

#[cfg(feature = "persistence")]
mod local;

/// Why a persistence operation could not be carried out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PersistenceError {
    /// No host installed a persistence seam, so this build cannot reach a
    /// store.
    Unavailable,
    /// The world holds no persistence store.
    NotConfigured,
    /// The slot index lies outside the store's configured range.
    InvalidSlot {
        /// The slot index asked for.
        slot: u32,
        /// The number of slots the store keeps.
        max_slots: u32,
    },
    /// The store refused the operation: an I/O failure, an unsupported save
    /// schema or a document it cannot read.
    Storage(String),
}

/// One stored save, as the store hands it back.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct StoredSave {
    /// When the save was written, in seconds since the Unix epoch.
    pub timestamp_unix_seconds: i64,
    /// The metadata written with the save.
    pub metadata: BTreeMap<String, String>,
    /// The save's value tree, as `acacia_binary` bytes.
    pub data: Vec<u8>,
}

/// One occupied save slot, as the store lists it.
#[derive(Clone, Debug, PartialEq)]
pub struct SaveSlot {
    /// The slot index.
    pub slot: u32,
    /// When the save was written, in seconds since the Unix epoch.
    pub timestamp_unix_seconds: i64,
    /// The play time recorded with the save, when there is one.
    pub playtime_seconds: Option<f64>,
    /// The thumbnail recorded with the save, when there is one.
    pub thumbnail_path: Option<String>,
    /// The metadata written with the save.
    pub metadata: BTreeMap<String, String>,
}

/// The persistence operations a [`ScriptCtx`](super::ScriptCtx) issues, as
/// pointers into the image that owns the persistence store.
///
/// Its layout and the meaning of each entry are part of the script plugin
/// contract, like the other seams, so changing either bumps
/// [`SCRIPT_ABI_REVISION`](crate::registry::records::SCRIPT_ABI_REVISION). The
/// entries are plain Rust `fn` pointers for the reason the asset seam's are:
/// host and plugin are built by one compiler from one source tree.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct PersistenceSeam {
    /// Write a save into a slot with its metadata.
    write_save: fn(&World, u32, &[u8], &BTreeMap<String, String>) -> Result<(), PersistenceError>,
    /// Replace the buffer with the save in a slot, answering whether there was
    /// one; an empty slot leaves the buffer alone.
    read_save: fn(&World, u32, &mut StoredSave) -> Result<bool, PersistenceError>,
    /// Whether a slot holds a save.
    save_exists: fn(&World, u32) -> Result<bool, PersistenceError>,
    /// Delete the save in a slot.
    delete_save: fn(&World, u32) -> Result<(), PersistenceError>,
    /// Replace the buffer with every occupied slot.
    list_saves: fn(&World, &mut Vec<SaveSlot>) -> Result<(), PersistenceError>,
    /// Write the options document for a type id.
    write_options: fn(&World, u64, &[u8]) -> Result<(), PersistenceError>,
    /// Replace the buffer with the options document for a type id, answering
    /// whether there was one; a missing document leaves the buffer alone.
    read_options: fn(&World, u64, &mut Vec<u8>) -> Result<bool, PersistenceError>,
    /// Delete the options document for a type id.
    reset_options: fn(&World, u64) -> Result<(), PersistenceError>,
}

impl PersistenceSeam {
    /// A seam that reaches nothing: every entry fails with
    /// [`PersistenceError::Unavailable`].
    pub fn unavailable() -> Self {
        Self {
            write_save: |_, _, _, _| Err(PersistenceError::Unavailable),
            read_save: |_, _, _| Err(PersistenceError::Unavailable),
            save_exists: |_, _| Err(PersistenceError::Unavailable),
            delete_save: |_, _| Err(PersistenceError::Unavailable),
            list_saves: |_, _| Err(PersistenceError::Unavailable),
            write_options: |_, _, _| Err(PersistenceError::Unavailable),
            read_options: |_, _, _| Err(PersistenceError::Unavailable),
            reset_options: |_, _| Err(PersistenceError::Unavailable),
        }
    }

    /// Write `data` into `slot` with `metadata`.
    pub fn write_save(
        &self,
        world: &World,
        slot: u32,
        data: &[u8],
        metadata: &BTreeMap<String, String>,
    ) -> Result<(), PersistenceError> {
        (self.write_save)(world, slot, data, metadata)
    }

    /// Put the save in `slot` into `out`, answering whether there was one.
    /// `Ok(false)` leaves `out` untouched.
    pub fn read_save(
        &self,
        world: &World,
        slot: u32,
        out: &mut StoredSave,
    ) -> Result<bool, PersistenceError> {
        (self.read_save)(world, slot, out)
    }

    /// Whether `slot` holds a save.
    pub fn save_exists(&self, world: &World, slot: u32) -> Result<bool, PersistenceError> {
        (self.save_exists)(world, slot)
    }

    /// Delete the save in `slot`.
    pub fn delete_save(&self, world: &World, slot: u32) -> Result<(), PersistenceError> {
        (self.delete_save)(world, slot)
    }

    /// Replace `out` with every occupied slot.
    pub fn list_saves(
        &self,
        world: &World,
        out: &mut Vec<SaveSlot>,
    ) -> Result<(), PersistenceError> {
        (self.list_saves)(world, out)
    }

    /// Write `data` as the options document for `type_id`.
    pub fn write_options(
        &self,
        world: &World,
        type_id: u64,
        data: &[u8],
    ) -> Result<(), PersistenceError> {
        (self.write_options)(world, type_id, data)
    }

    /// Put the options document for `type_id` into `out`, answering whether
    /// there was one. `Ok(false)` leaves `out` untouched.
    pub fn read_options(
        &self,
        world: &World,
        type_id: u64,
        out: &mut Vec<u8>,
    ) -> Result<bool, PersistenceError> {
        (self.read_options)(world, type_id, out)
    }

    /// Delete the options document for `type_id`.
    pub fn reset_options(&self, world: &World, type_id: u64) -> Result<(), PersistenceError> {
        (self.reset_options)(world, type_id)
    }
}

impl Default for PersistenceSeam {
    /// The seam an image builds for itself: [`local`](Self::local) where the
    /// image links the store, [`unavailable`](Self::unavailable) where it does
    /// not.
    fn default() -> Self {
        #[cfg(feature = "persistence")]
        {
            Self::local()
        }
        #[cfg(not(feature = "persistence"))]
        {
            Self::unavailable()
        }
    }
}
