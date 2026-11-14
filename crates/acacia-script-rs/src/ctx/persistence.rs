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
//! managed type of the same name writes. Scripts reach it through
//! [`ScriptCtx::saves`](super::ScriptCtx::saves) and
//! [`ScriptCtx::options`](super::ScriptCtx::options), which encode and decode
//! those trees by the managed `SaveSystem` and `Options` rules.

use alloc::collections::BTreeMap;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use core::fmt;

use acacia_ecs::World;

use super::ScriptCtx;
use crate::tree::TreeError;

#[cfg(feature = "persistence")]
mod local;
mod options;
mod saves;

pub use options::OptionsStore;
pub use saves::{SaveMetadata, Saves};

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

impl fmt::Display for PersistenceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Unavailable => f.write_str("this build reaches no persistence store"),
            Self::NotConfigured => f.write_str("the world holds no persistence store"),
            Self::InvalidSlot { slot, max_slots } => {
                write!(
                    f,
                    "save slot {slot} is outside the store's {max_slots} slots"
                )
            }
            Self::Storage(message) => f.write_str(message),
        }
    }
}

impl core::error::Error for PersistenceError {}

/// Why a [`Saves`] or [`OptionsStore`] call failed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum StoreError {
    /// The store could not be reached, or refused the operation.
    Persistence(PersistenceError),
    /// The value does not write as a tree, or the stored tree does not read
    /// as the type. The path and reason are the ones the managed
    /// `TreeValueException` gives for the same tree.
    Tree(TreeError),
    /// An argument the managed API rejects as well: a blank metadata key,
    /// thumbnail path or field name, a play time that is negative or not
    /// finite, or a field the type does not store.
    InvalidArgument(String),
}

impl From<PersistenceError> for StoreError {
    fn from(error: PersistenceError) -> Self {
        Self::Persistence(error)
    }
}

impl From<TreeError> for StoreError {
    fn from(error: TreeError) -> Self {
        Self::Tree(error)
    }
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Persistence(error) => write!(f, "{error}"),
            Self::Tree(error) => write!(f, "{error}"),
            Self::InvalidArgument(message) => f.write_str(message),
        }
    }
}

impl core::error::Error for StoreError {}

/// Fails unless `value` holds something other than white space, as the managed
/// `RequireName` guard does.
fn require_name(value: &str, what: &str) -> Result<(), StoreError> {
    if value.trim().is_empty() {
        return Err(StoreError::InvalidArgument(format!(
            "{what} must not be empty."
        )));
    }
    Ok(())
}

impl ScriptCtx<'_> {
    /// The save slots of the world's persistence store, the slots the managed
    /// `SaveSystem` reads and writes.
    pub fn saves(&self) -> Saves<'_> {
        Saves::new(*self.seams().persistence(), self.world_ref())
    }

    /// The options documents of the world's persistence store, the documents
    /// the managed `Options` reads and writes.
    pub fn options(&self) -> OptionsStore<'_> {
        OptionsStore::new(*self.seams().persistence(), self.world_ref())
    }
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

/// The metadata pairs a save is stored with.
type MetadataPairs = BTreeMap<String, String>;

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
    write_save: fn(&World, u32, &[u8], &MetadataPairs) -> Result<(), PersistenceError>,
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
