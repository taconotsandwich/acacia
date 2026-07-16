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
    use acacia_ecs::World;
    use acacia_scripting_core::field_map::{
        seal_script_layout_fingerprint, FieldBlobEntry, FieldMapResource,
    };
    use acacia_scripting_core::script_packet::wire::OwnerKey;
    use acacia_scripting_core::{
        begin_script_storage_mutation_publication, publish_script_storage_mutations,
        ScriptMutationJournal, ScriptStorageMutation,
    };

    use super::*;

    fn owner_with_attachment(
        entity_bits: u64,
        type_id: u64,
        layout_id: u64,
        attachment_identity: u64,
    ) -> ScriptOwnerIdentity {
        ScriptOwnerIdentity {
            entity_bits,
            type_id,
            layout_id,
            attachment_identity,
        }
    }

    fn owner(entity_bits: u64, type_id: u64) -> ScriptOwnerIdentity {
        owner_with_attachment(entity_bits, type_id, 20, 30)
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

    #[test]
    fn storage_mutation_observer_evicts_only_removed_script_owners() {
        let updated = owner(1, 10);
        let removed = owner_with_attachment(2, 10, 20, 40);
        let current = owner_with_attachment(2, 10, 20, 50);
        let mut store = ScriptPacketRevisionStore::default();
        store.observe(updated, Some(&[1]), &[]).unwrap();
        store.observe(removed, Some(&[2]), &[]).unwrap();
        store.observe(current, Some(&[3]), &[]).unwrap();
        let mut world = World::new();
        world.insert_resource(store);
        super::super::install_script_storage_mutation_observer(&mut world);
        let updated_key = OwnerKey::script(updated.entity_bits, updated.type_id, 20, 30).unwrap();
        let removed_key = OwnerKey::script(removed.entity_bits, removed.type_id, 20, 40).unwrap();

        publish_script_storage_mutations(
            &mut world,
            &[
                ScriptStorageMutation::updated(updated_key),
                ScriptStorageMutation::removed(removed_key),
            ],
        )
        .unwrap();

        let store = world.resource::<ScriptPacketRevisionStore>();
        assert!(store.owners.contains_key(&updated));
        assert!(!store.owners.contains_key(&removed));
        assert!(store.owners.contains_key(&current));
        assert_eq!(
            world
                .resource::<ScriptMutationJournal>()
                .read()
                .owner_resyncs,
            vec![updated_key, removed_key]
        );
    }

    #[test]
    fn attachment_revisions_are_isolated_and_stale_removal_preserves_current_owner() {
        let fields =
            FieldMapResource::from_entries(vec![seal_script_layout_fingerprint(FieldBlobEntry {
                network_schema_id: 0,
                type_id: 10,
                layout_fingerprint: 0,
                type_aliases: Vec::new(),
                blob_size: 0,
                blob_alignment: 1,
                fields: Vec::new(),
                dynamic_fields: Vec::new(),
                default_blob: Vec::new(),
                dynamic_defaults: Vec::new(),
            })
            .unwrap()]);
        let layout_id = fields.script_packet_layout_id(10).unwrap();
        let stale = owner_with_attachment(1, 10, layout_id, 30);
        let current = owner_with_attachment(1, 10, layout_id, 40);
        let mut store = ScriptPacketRevisionStore::default();
        let stale_first = store.observe(stale, Some(&[1]), &[]).unwrap();
        let current_first = store.observe(current, Some(&[2]), &[]).unwrap();
        let stale_changed = store.observe(stale, Some(&[3]), &[]).unwrap();

        assert_eq!(stale_first.owner_revision, 1);
        assert_eq!(current_first.owner_revision, 1);
        assert_eq!(stale_changed.owner_revision, 2);
        assert_eq!(
            store.observe(current, Some(&[2]), &[]).unwrap(),
            current_first
        );

        let mut world = World::new();
        world.insert_resource(store);
        world.insert_resource(fields);
        super::super::script_owner_removed(
            &mut world,
            stale.entity_bits,
            stale.type_id,
            stale.attachment_identity,
        )
        .unwrap();

        let store = world.resource::<ScriptPacketRevisionStore>();
        assert!(!store.owners.contains_key(&stale));
        assert!(store.owners.contains_key(&current));
        assert_eq!(
            store.owners.get(&current).unwrap().owner_revision.get(),
            current_first.owner_revision
        );
    }

    #[test]
    fn entity_removals_join_an_active_storage_publication() {
        let mut store = ScriptPacketRevisionStore::default();
        for identity in [owner(1, 10), owner(2, 10)] {
            store.observe(identity, Some(&[1]), &[]).unwrap();
        }
        let mut world = World::new();
        world.insert_resource(store);
        let publication = begin_script_storage_mutation_publication(&mut world, true)
            .unwrap()
            .unwrap();
        let revision = publication.revision();

        assert_eq!(
            super::super::script_entity_removed(&mut world, 1).unwrap(),
            revision
        );
        assert_eq!(
            super::super::script_entity_removed(&mut world, 2).unwrap(),
            revision
        );
        assert!(world
            .resource::<ScriptPacketRevisionStore>()
            .owners
            .is_empty());
        assert!(world
            .resource::<ScriptMutationJournal>()
            .full_resync_required());

        publication.finish(&mut world, &[]);
    }

    #[test]
    fn packet_mutations_advance_an_active_storage_publication() {
        let mut world = World::new();
        let publication = begin_script_storage_mutation_publication(&mut world, true)
            .unwrap()
            .unwrap();
        let initial = publication.revision();

        let advanced = super::super::advance_packet_mutation_epoch(&mut world).unwrap();
        assert_ne!(advanced, initial);
        assert_eq!(publication.revision(), advanced);
        assert_eq!(
            super::super::advance_storage_epoch(&mut world).unwrap(),
            advanced
        );
        publication.finish(&mut world, &[]);
    }
}
