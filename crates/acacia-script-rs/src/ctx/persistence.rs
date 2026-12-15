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

pub use acacia_core::{PersistenceError, SaveMetadata};
use acacia_core::{SaveDocument, SaveSlotInfo};
use acacia_ecs::World;

use super::ScriptCtx;

#[cfg(feature = "persistence")]
mod local;
mod options;
mod saves;

pub use options::OptionsStore;
pub use saves::Saves;

/// Fails unless `value` holds something other than white space, as the managed
/// `RequireName` guard does.
fn require_name(value: &str, what: &str) -> Result<(), PersistenceError> {
    if value.trim().is_empty() {
        return Err(PersistenceError::InvalidArgument(format!("{what} must not be empty.")));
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

/// The metadata pairs a save is stored with.
type MetadataPairs = BTreeMap<String, String>;

/// The persistence operations a [`ScriptCtx`](super::ScriptCtx) issues, as
/// pointers into the image that owns the persistence store.
///
/// Its layout and the meaning of each entry are part of the script plugin
/// contract, like the other seams, so changing either bumps
/// [`SCRIPT_ABI_REVISION`](acacia_script_manifest::SCRIPT_ABI_REVISION). The
/// entries are plain Rust `fn` pointers for the reason the asset seam's are:
/// host and plugin are built by one compiler from one source tree.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct PersistenceSeam {
    /// Write a save into a slot with its metadata.
    write_save: fn(&World, u32, &[u8], &MetadataPairs) -> Result<(), PersistenceError>,
    /// Replace the buffer with the save in a slot, answering whether there was
    /// one; an empty slot leaves the buffer alone.
    read_save: fn(&World, u32, &mut SaveDocument) -> Result<bool, PersistenceError>,
    /// Whether a slot holds a save.
    save_exists: fn(&World, u32) -> Result<bool, PersistenceError>,
    /// Delete the save in a slot.
    delete_save: fn(&World, u32) -> Result<(), PersistenceError>,
    /// Replace the buffer with every occupied slot.
    list_saves: fn(&World, &mut Vec<SaveSlotInfo>) -> Result<(), PersistenceError>,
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
    pub fn read_save(&self, world: &World, slot: u32, out: &mut SaveDocument) -> Result<bool, PersistenceError> {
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
    pub fn list_saves(&self, world: &World, out: &mut Vec<SaveSlotInfo>) -> Result<(), PersistenceError> {
        (self.list_saves)(world, out)
    }

    /// Write `data` as the options document for `type_id`.
    pub fn write_options(&self, world: &World, type_id: u64, data: &[u8]) -> Result<(), PersistenceError> {
        (self.write_options)(world, type_id, data)
    }

    /// Put the options document for `type_id` into `out`, answering whether
    /// there was one. `Ok(false)` leaves `out` untouched.
    pub fn read_options(&self, world: &World, type_id: u64, out: &mut Vec<u8>) -> Result<bool, PersistenceError> {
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
