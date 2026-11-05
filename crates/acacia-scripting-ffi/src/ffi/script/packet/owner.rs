use std::collections::HashMap;

use acacia_core::{Entity, Resource};
use acacia_ecs::World;
use acacia_scripting_core::ManagedScriptStore;
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_packet::{
    OwnerKey, OwnerKind, PacketStatus, Revision, RevisionExhausted,
};

use super::decode::{PacketFailure, PacketResult};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) struct ScriptOwnerIdentity {
    pub(super) entity_bits: u64,
    pub(super) type_id: u64,
    pub(super) layout_id: u64,
    pub(super) attachment_identity: u64,
}

impl From<OwnerKey> for ScriptOwnerIdentity {
    fn from(owner: OwnerKey) -> Self {
        Self {
            entity_bits: owner.entity_bits,
            type_id: owner.concrete_type_id,
            layout_id: owner.layout_id,
            attachment_identity: owner.table_owner_id,
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct DynamicRevision {
    source_version: u64,
    packet_revision: Revision,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct ScriptOwnerRevisions {
    owner_revision: Revision,
    fixed_revision: Revision,
    fixed_snapshot: Option<Vec<u8>>,
    dynamic: HashMap<u32, DynamicRevision>,
}

impl Default for ScriptOwnerRevisions {
    fn default() -> Self {
        Self {
            owner_revision: Revision::FIRST,
            fixed_revision: Revision::FIRST,
            fixed_snapshot: None,
            dynamic: HashMap::new(),
        }
    }
}

#[derive(Default)]
pub(super) struct ScriptPacketRevisionStore {
    owners: HashMap<ScriptOwnerIdentity, ScriptOwnerRevisions>,
}

impl Resource for ScriptPacketRevisionStore {}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct ObservedOwnerRevisions {
    pub(super) owner_revision: u64,
    pub(super) fixed_revision: u64,
    pub(super) changed: bool,
}

pub(super) struct PreparedOwnerRevisionCommit {
    owner: ScriptOwnerIdentity,
    state: ScriptOwnerRevisions,
    result: ObservedOwnerRevisions,
}

impl PreparedOwnerRevisionCommit {
    pub(super) const fn result(&self) -> ObservedOwnerRevisions {
        self.result
    }

    pub(super) fn field_revision(&self, field_id: u32) -> Option<u64> {
        self.state
            .dynamic
            .get(&field_id)
            .map(|revision| revision.packet_revision.get())
    }
}

impl ScriptPacketRevisionStore {
    pub(super) fn evict_owner(&mut self, owner: ScriptOwnerIdentity) -> bool {
        self.owners.remove(&owner).is_some()
    }

    pub(super) fn evict_script_type(&mut self, entity_bits: u64, type_id: u64) -> usize {
        let before = self.owners.len();
        self.owners
            .retain(|owner, _| owner.entity_bits != entity_bits || owner.type_id != type_id);
        before - self.owners.len()
    }

    #[cfg(test)]
    pub(super) fn contains_script_type(&self, entity_bits: u64, type_id: u64) -> bool {
        self.owners
            .keys()
            .any(|owner| owner.entity_bits == entity_bits && owner.type_id == type_id)
    }

    pub(super) fn evict_entity(&mut self, entity_bits: u64) -> usize {
        let before = self.owners.len();
        self.owners
            .retain(|owner, _| owner.entity_bits != entity_bits);
        before - self.owners.len()
    }

    pub(super) fn clear(&mut self) {
        self.owners.clear();
    }

    pub(super) fn observe(
        &mut self,
        owner: ScriptOwnerIdentity,
        fixed: Option<&[u8]>,
        dynamic_versions: &[(u32, u64)],
    ) -> Result<ObservedOwnerRevisions, RevisionExhausted> {
        let mut state = self.owners.get(&owner).cloned().unwrap_or_default();
        let mut changed = false;

        if let Some(fixed) = fixed {
            match &state.fixed_snapshot {
                Some(previous) if previous.as_slice() != fixed => {
                    state.fixed_revision = state.fixed_revision.checked_next()?;
                    state.fixed_snapshot = Some(fixed.to_vec());
                    changed = true;
                }
                None => state.fixed_snapshot = Some(fixed.to_vec()),
                Some(_) => {}
            }
        }

        for &(field_id, source_version) in dynamic_versions {
            match state.dynamic.get_mut(&field_id) {
                Some(field) if field.source_version != source_version => {
                    field.source_version = source_version;
                    field.packet_revision = field.packet_revision.checked_next()?;
                    changed = true;
                }
                None => {
                    state.dynamic.insert(
                        field_id,
                        DynamicRevision {
                            source_version,
                            packet_revision: Revision::FIRST,
                        },
                    );
                }
                Some(_) => {}
            }
        }

        if changed {
            state.owner_revision = state.owner_revision.checked_next()?;
        }
        let result = ObservedOwnerRevisions {
            owner_revision: state.owner_revision.get(),
            fixed_revision: state.fixed_revision.get(),
            changed,
        };
        self.owners.insert(owner, state);
        Ok(result)
    }

    pub(super) fn field_revision(&self, owner: ScriptOwnerIdentity, field_id: u32) -> Option<u64> {
        self.owners
            .get(&owner)?
            .dynamic
            .get(&field_id)
            .map(|revision| revision.packet_revision.get())
    }

    #[cfg(test)]
    pub(super) fn commit_patch(
        &mut self,
        owner: ScriptOwnerIdentity,
        fixed_snapshot: Option<(Vec<u8>, bool)>,
        dynamic_versions: &[(u32, u64, bool)],
        changed: bool,
    ) -> Result<ObservedOwnerRevisions, RevisionExhausted> {
        let prepared =
            self.prepare_commit_patch(owner, fixed_snapshot, dynamic_versions, changed)?;
        Ok(self.apply_prepared(prepared))
    }

    pub(super) fn prepare_commit_patch(
        &self,
        owner: ScriptOwnerIdentity,
        fixed_snapshot: Option<(Vec<u8>, bool)>,
        dynamic_versions: &[(u32, u64, bool)],
        changed: bool,
    ) -> Result<PreparedOwnerRevisionCommit, RevisionExhausted> {
        let mut state = self.owners.get(&owner).cloned().unwrap_or_default();
        if let Some((snapshot, fixed_changed)) = fixed_snapshot {
            state.fixed_snapshot = Some(snapshot);
            if fixed_changed {
                state.fixed_revision = state.fixed_revision.checked_next()?;
            }
        }
        for &(field_id, source_version, field_changed) in dynamic_versions {
            let field = state.dynamic.entry(field_id).or_insert(DynamicRevision {
                source_version,
                packet_revision: Revision::FIRST,
            });
            field.source_version = source_version;
            if field_changed {
                field.packet_revision = field.packet_revision.checked_next()?;
            }
        }
        if changed {
            state.owner_revision = state.owner_revision.checked_next()?;
        }
        let result = ObservedOwnerRevisions {
            owner_revision: state.owner_revision.get(),
            fixed_revision: state.fixed_revision.get(),
            changed,
        };
        Ok(PreparedOwnerRevisionCommit {
            owner,
            state,
            result,
        })
    }

    pub(super) fn apply_prepared(
        &mut self,
        prepared: PreparedOwnerRevisionCommit,
    ) -> ObservedOwnerRevisions {
        self.owners.insert(prepared.owner, prepared.state);
        prepared.result
    }
}

pub(super) fn entity_from_bits(bits: u64) -> Entity {
    Entity::new(bits as u32, (bits >> 32) as u32)
}

pub(super) fn validate_script_attachment(world: &World, owner: OwnerKey) -> PacketResult<()> {
    if owner.owner_kind != OwnerKind::Script {
        return Ok(());
    }
    let entity = entity_from_bits(owner.entity_bits);
    if !world.is_alive(entity) {
        return Ok(());
    }
    let store = world.get_resource::<ManagedScriptStore>();
    let Some(entry) = store
        .as_deref()
        .and_then(|store| store.get(entity, ScriptTypeId(owner.concrete_type_id)))
        .filter(|entry| entry.slot().gc_handle != 0)
    else {
        return Ok(());
    };
    if entry.attachment_identity() != owner.table_owner_id {
        return Err(PacketFailure::new(
            PacketStatus::IdentityMismatch,
            "script owner attachment identity changed",
        ));
    }
    Ok(())
}

#[cfg(test)]
#[path = "../../../tests/ffi/script/packet/owner/mod.rs"]
mod tests;
