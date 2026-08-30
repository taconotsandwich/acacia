use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::world::ComponentHook;
use acacia_ecs::{ChangeReader, Disabled, DisabledByParent, Resource, World};
use acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId};
use acacia_scripting_core::script_slot::ScriptSlot;
use acacia_scripting_core::script_type_map::ScriptTypeMap;
use acacia_scripting_core::{ManagedScriptStore, ManagedScriptStoreRevisions};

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

#[cfg(test)]
pub(super) use runtime::hook_installation_count;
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
