//! The persistence seam's local arm: every entry reaches the
//! `acacia_storage::SaveSystem` the world holds, the store the managed
//! `SaveSystem` and options write through.

use acacia_core::__private::sync::Mutex;
use acacia_core::{SaveDocument, SaveSlotInfo};
use alloc::collections::BTreeMap;

use acacia_ecs::World;
use acacia_storage::{Options, SaveSystem};

use super::{PersistenceError, PersistenceSeam};

/// Serializes the store operations scripts issue. The options document is one
/// file that every options write reads, changes and writes back, so two scripts
/// saving options at once from the parallel window would otherwise lose a write.
static STORE: Mutex<()> = Mutex::new(());

/// Run `operation` against the world's store, one script operation at a time.
fn with_store<R>(
    world: &World,
    operation: impl FnOnce(&SaveSystem) -> Result<R, PersistenceError>,
) -> Result<R, PersistenceError> {
    let saves = world
        .get_resource::<SaveSystem>()
        .map(|saves| (*saves).clone())
        .ok_or(PersistenceError::NotConfigured)?;
    let _turn = STORE.lock();
    operation(&saves)
}

fn with_options<R>(
    world: &World,
    operation: impl FnOnce(&Options) -> Result<R, PersistenceError>,
) -> Result<R, PersistenceError> {
    let options = world
        .get_resource::<Options>()
        .map(|options| (*options).clone())
        .ok_or(PersistenceError::NotConfigured)?;
    operation(&options)
}

fn write_save(
    world: &World,
    slot: u32,
    data: &[u8],
    metadata: &BTreeMap<String, String>,
) -> Result<(), PersistenceError> {
    with_store(world, |store| store.write_raw(slot, data.to_vec(), metadata.clone())).map(drop)
}

fn read_save(world: &World, slot: u32, out: &mut SaveDocument) -> Result<bool, PersistenceError> {
    let Some(document) = with_store(world, |store| store.read_raw(slot))? else {
        return Ok(false);
    };
    *out = document;
    Ok(true)
}

fn list_saves(world: &World, out: &mut Vec<SaveSlotInfo>) -> Result<(), PersistenceError> {
    *out = with_store(world, SaveSystem::list_slots)?;
    Ok(())
}

fn read_options(world: &World, type_id: u64, out: &mut Vec<u8>) -> Result<bool, PersistenceError> {
    let Some(data) = with_options(world, |options| options.load_raw(type_id))? else {
        return Ok(false);
    };
    *out = data;
    Ok(true)
}

impl PersistenceSeam {
    /// The seam for the image that links the store: every entry reaches the
    /// `SaveSystem` and `Options` resources of the world it is handed, and a
    /// world without them answers [`PersistenceError::NotConfigured`].
    ///
    /// The host builds its seams here, so the pointers it hands a plugin reach
    /// the host's store.
    pub fn local() -> Self {
        Self {
            write_save,
            read_save,
            save_exists: |world, slot| with_store(world, |store| store.exists(slot)),
            delete_save: |world, slot| with_store(world, |store| store.delete_slot(slot)),
            list_saves,
            write_options: |world, type_id, data| {
                with_options(world, |options| options.save_raw(type_id, data.to_vec()))
            },
            read_options,
            reset_options: |world, type_id| with_options(world, |options| options.reset_raw(type_id)),
        }
    }
}
