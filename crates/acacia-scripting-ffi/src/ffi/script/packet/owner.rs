use std::collections::HashMap;

use acacia_core::{Entity, Resource};
use acacia_ecs::World;
use acacia_scripting_core::script_host::ScriptTypeId;
use acacia_scripting_core::script_packet::{
    OwnerKey, OwnerKind, PacketStatus, Revision, RevisionExhausted,
};
use acacia_scripting_core::ManagedScriptStore;

use super::decode::{PacketFailure, PacketResult};

#[derive(Clone, Copy, Debug, Eq, Hash, PartialEq)]
pub(super) struct ScriptOwnerIdentity {
    pub(super) entity_bits: u64,
    pub(super) type_id: u64,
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
    let Some(entry) = world
        .get_resource::<ManagedScriptStore>()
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
mod tests {
    use super::*;

    fn owner(entity_bits: u64, type_id: u64) -> ScriptOwnerIdentity {
        ScriptOwnerIdentity {
            entity_bits,
            type_id,
        }
    }

    #[test]
    fn observations_cover_all_sections_and_no_ops_preserve_revisions() {
        let mut store = ScriptPacketRevisionStore::default();
        let identity = owner(1, 2);
        let first = store
            .observe(identity, Some(&[1, 2]), &[(3, 10), (4, 20)])
            .unwrap();
        assert_eq!(first.owner_revision, 1);
        assert_eq!(first.fixed_revision, 1);
        assert!(!first.changed);
        assert_eq!(store.field_revision(identity, 3), Some(1));

        let same = store
            .observe(identity, Some(&[1, 2]), &[(3, 10), (4, 20)])
            .unwrap();
        assert_eq!(same, first);

        let changed = store
            .observe(identity, Some(&[1, 2]), &[(3, 10), (4, 21)])
            .unwrap();
        assert_eq!(changed.owner_revision, 2);
        assert!(changed.changed);
        assert_eq!(store.field_revision(identity, 3), Some(1));
        assert_eq!(store.field_revision(identity, 4), Some(2));
    }

    #[test]
    fn detach_despawn_and_world_reset_evict_revision_rows() {
        let mut store = ScriptPacketRevisionStore::default();
        for identity in [owner(1, 10), owner(1, 11), owner(2, 10)] {
            store.observe(identity, Some(&[]), &[]).unwrap();
        }
        assert!(store.evict_owner(owner(1, 10)));
        assert!(!store.evict_owner(owner(1, 10)));
        assert_eq!(store.evict_entity(1), 1);
        assert_eq!(store.evict_entity(1), 0);
        store.clear();
        assert!(store.owners.is_empty());
    }

    #[test]
    fn exhaustion_leaves_observation_and_commit_state_unchanged() {
        let identity = owner(1, 2);
        let exhausted = Revision::new(u64::MAX).unwrap();
        let initial = ScriptOwnerRevisions {
            owner_revision: exhausted,
            fixed_revision: Revision::FIRST,
            fixed_snapshot: Some(vec![1]),
            dynamic: HashMap::from([(
                3,
                DynamicRevision {
                    source_version: 10,
                    packet_revision: Revision::FIRST,
                },
            )]),
        };
        let mut store = ScriptPacketRevisionStore {
            owners: HashMap::from([(identity, initial.clone())]),
        };
        assert!(store.observe(identity, Some(&[2]), &[(3, 10)]).is_err());
        assert_eq!(store.owners.get(&identity), Some(&initial));

        assert!(store
            .commit_patch(identity, Some((vec![2], true)), &[(3, 11, true)], true,)
            .is_err());
        assert_eq!(store.owners.get(&identity), Some(&initial));
    }
}
