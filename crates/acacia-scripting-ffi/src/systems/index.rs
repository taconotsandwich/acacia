use std::collections::{HashMap, HashSet};

use acacia_core::Entity;
use acacia_ecs::{ChangeReader, Resource, World};
use acacia_scripting_core::fixed_field_blob::current_fixed_field_blob_generation;
use acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId};
use acacia_scripting_core::script_packet::{DispatchFixedBlob, DispatchPhaseEntry};
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{ManagedScriptEntry, ManagedScriptStore, ManagedScriptStoreRevisions};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct DispatchIndexKey {
    pub(crate) entity: Entity,
    pub(crate) script_type_id: ScriptTypeId,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct DispatchAttachmentKey {
    pub(crate) key: DispatchIndexKey,
    pub(crate) attachment_identity: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct DispatchSortKey {
    execution_order: i32,
    registration_index: u32,
    sequence: u64,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct IndexedScript {
    pub(crate) key: DispatchIndexKey,
    pub(crate) attachment_identity: u64,
    pub(crate) gc_handle: u64,
    pub(crate) entity_bits: u64,
    pub(crate) callback_mask: u16,
    pub(crate) enabled: u8,
    pub(crate) started: u8,
    pub(crate) script_type_id: u64,
    pub(crate) active_in_hierarchy: bool,
    pub(crate) phase_active_in_hierarchy: bool,
    /// The blob of the store entry this row was read from, as of the generation
    /// it carries. The index reads it again whenever the generation moves.
    pub(crate) fixed_blob: DispatchFixedBlob,
}

impl IndexedScript {
    /// The dispatch entry for this script, carrying the address of its fixed
    /// fields so the managed callback reads and writes them in place.
    pub(crate) fn phase_entry(&self, flags: u32) -> DispatchPhaseEntry {
        DispatchPhaseEntry {
            gc_handle: self.gc_handle,
            entity_bits: self.entity_bits,
            script_type_id: self.script_type_id,
            flags,
            fixed_blob: self.fixed_blob,
        }
    }
}

/// The blob a dispatch entry carries for `entry`, or none when the script has
/// no fixed fields; managed code then looks the blob up itself.
fn captured_fixed_blob(entry: &ManagedScriptEntry) -> DispatchFixedBlob {
    let Some(len) = u32::try_from(entry.fixed_fields().len())
        .ok()
        .filter(|len| *len != 0)
    else {
        return DispatchFixedBlob::default();
    };
    DispatchFixedBlob {
        address: entry.fixed_fields_address() as u64,
        len,
        generation: current_fixed_field_blob_generation(),
    }
}

#[derive(Clone, Copy, Debug)]
struct DispatchEntry {
    sort_key: DispatchSortKey,
    script: IndexedScript,
}

pub struct ScriptDispatchIndex {
    entries: Vec<DispatchEntry>,
    positions: HashMap<DispatchIndexKey, usize>,
    by_entity: HashMap<Entity, Vec<DispatchIndexKey>>,
    update_entries: Vec<usize>,
    fixed_entries: Vec<usize>,
    late_entries: Vec<usize>,
    phase_activity_dirty: HashSet<Entity>,
    transition_activity_dirty: HashSet<Entity>,
    activity_changes: ChangeReader,
    order_dirty: bool,
    phase_indexes_dirty: bool,
    observed_type_revision: u64,
    observed_store_revisions: ManagedScriptStoreRevisions,
    /// The fixed-field blob generation every row's blob was last read at.
    fixed_blob_generation: u64,
    rebuild_count: u64,
    metadata_sync_count: u64,
    #[cfg(test)]
    derived_rebuild_count: u64,
}

impl Resource for ScriptDispatchIndex {}

mod activity;
mod phase;
mod runtime;
mod storage;
mod sync;

pub(crate) use runtime::{ensure_dispatch_index, refresh_indexed_phase_activity};
pub(crate) use runtime::{
    index_attached_script, indexed_handles_for_entity, remove_indexed_entity,
    remove_indexed_script, set_indexed_enabled,
};

#[cfg(test)]
#[path = "../tests/systems/index/revision_tests/mod.rs"]
mod revision_tests;
#[cfg(test)]
#[path = "../tests/systems/index/mod.rs"]
mod tests;
