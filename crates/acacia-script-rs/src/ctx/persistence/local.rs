//! The persistence seam's local arm: every entry reaches the
//! `acacia_storage::PersistenceManager` the world holds, the store the managed
//! `SaveSystem` and options write through.

use acacia_core::__private::sync::Mutex;
use alloc::collections::BTreeMap;

use acacia_ecs::World;
use acacia_storage::{PersistenceError as StoreFailure, PersistenceManager, SaveSlotInfo};

use super::{PersistenceError, PersistenceSeam, SaveSlot, StoredSave};

/// Serializes the store operations scripts issue. The options document is one
/// file that every options write reads, changes and writes back, so two scripts
/// saving options at once from the parallel window would otherwise lose a write.
static STORE: Mutex<()> = Mutex::new(());

/// Run `operation` against the world's store, one script operation at a time.
fn with_store<R>(
    world: &World,
    operation: impl FnOnce(&PersistenceManager) -> Result<R, StoreFailure>,
) -> Result<R, PersistenceError> {
    let manager = world
        .get_resource::<PersistenceManager>()
        .map(|manager| (*manager).clone())
        .ok_or(PersistenceError::NotConfigured)?;
    let _turn = STORE.lock();
    operation(&manager).map_err(flatten)
}

fn flatten(failure: StoreFailure) -> PersistenceError {
    match failure {
        StoreFailure::InvalidSlot {
            slot_index,
            max_save_slots,
        } => PersistenceError::InvalidSlot {
            slot: slot_index,
            max_slots: max_save_slots,
        },
        other => PersistenceError::Storage(other.to_string()),
    }
}

fn listed(info: SaveSlotInfo) -> SaveSlot {
    SaveSlot {
        slot: info.slot_index,
        timestamp_unix_seconds: info.timestamp_unix_seconds,
        playtime_seconds: info.playtime_seconds,
        thumbnail_path: info.thumbnail_path,
        metadata: info.metadata,
    }
}

fn write_save(
    world: &World,
    slot: u32,
    data: &[u8],
    metadata: &BTreeMap<String, String>,
) -> Result<(), PersistenceError> {
    with_store(world, |store| {
        store.write_save(slot, data.to_vec(), metadata.clone())
    })
    .map(drop)
}

fn read_save(world: &World, slot: u32, out: &mut StoredSave) -> Result<bool, PersistenceError> {
    let Some(document) = with_store(world, |store| store.read_save(slot))? else {
        return Ok(false);
    };
    *out = StoredSave {
        timestamp_unix_seconds: document.timestamp_unix_seconds,
        metadata: document.metadata,
        data: document.data,
    };
    Ok(true)
}

fn list_saves(world: &World, out: &mut Vec<SaveSlot>) -> Result<(), PersistenceError> {
    let slots = with_store(world, PersistenceManager::list_save_slots)?;
    out.clear();
    out.extend(slots.into_iter().map(listed));
    Ok(())
}

fn read_options(world: &World, type_id: u64, out: &mut Vec<u8>) -> Result<bool, PersistenceError> {
    let Some(data) = with_store(world, |store| store.read_options(type_id))? else {
        return Ok(false);
    };
    *out = data;
    Ok(true)
}

impl PersistenceSeam {
    /// The seam for the image that links the store: every entry reaches the
    /// `PersistenceManager` resource of the world it is handed, and a world
    /// without one answers [`PersistenceError::NotConfigured`].
    ///
    /// The host builds its seams here, so the pointers it hands a plugin reach
    /// the host's store.
    pub fn local() -> Self {
        Self {
            write_save,
            read_save,
            save_exists: |world, slot| with_store(world, |store| store.save_exists(slot)),
            delete_save: |world, slot| with_store(world, |store| store.delete_save(slot)),
            list_saves,
            write_options: |world, type_id, data| {
                with_store(world, |store| store.write_options(type_id, data.to_vec()))
            },
            read_options,
            reset_options: |world, type_id| with_store(world, |store| store.reset_options(type_id)),
        }
    }
}
