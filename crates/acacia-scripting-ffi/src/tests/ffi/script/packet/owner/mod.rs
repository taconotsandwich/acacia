use acacia_ecs::World;
use acacia_scripting_core::field_map::{
    FieldBlobEntry, FieldMapResource, seal_script_layout_fingerprint,
};
use acacia_scripting_core::script_packet::wire::OwnerKey;
use acacia_scripting_core::{
    ScriptMutationJournal, ScriptStorageMutation, begin_script_storage_mutation_publication,
    publish_script_storage_mutations,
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
fn observations_track_dynamic_versions_and_no_ops_preserve_revisions() {
    let mut store = ScriptPacketRevisionStore::default();
    let identity = owner(1, 2);
    let first = store.observe(identity, &[(3, 10), (4, 20)]).unwrap();
    assert_eq!(first.owner_revision, 1);
    assert_eq!(first.fixed_revision, 1);
    assert!(!first.changed);
    assert_eq!(store.field_revision(identity, 3), Some(1));

    let same = store.observe(identity, &[(3, 10), (4, 20)]).unwrap();
    assert_eq!(same, first);

    let changed = store.observe(identity, &[(3, 10), (4, 21)]).unwrap();
    assert_eq!(changed.owner_revision, 2);
    assert_eq!(changed.fixed_revision, 1);
    assert!(changed.changed);
    assert_eq!(store.field_revision(identity, 3), Some(1));
    assert_eq!(store.field_revision(identity, 4), Some(2));
}

#[test]
fn only_a_fixed_commit_advances_the_fixed_revision() {
    let mut store = ScriptPacketRevisionStore::default();
    let identity = owner(1, 2);
    store.observe(identity, &[(3, 10)]).unwrap();

    let dynamic_only = store
        .commit_patch(identity, false, &[(3, 11, true)], true)
        .unwrap();
    assert_eq!(dynamic_only.owner_revision, 2);
    assert_eq!(dynamic_only.fixed_revision, 1);

    let fixed = store.commit_patch(identity, true, &[], true).unwrap();
    assert_eq!(fixed.owner_revision, 3);
    assert_eq!(fixed.fixed_revision, 2);
    assert_eq!(
        store.observe(identity, &[(3, 11)]).unwrap(),
        ObservedOwnerRevisions {
            changed: false,
            ..fixed
        },
        "observing again finds nothing new once the commit is recorded"
    );
}

#[test]
fn detach_despawn_and_world_reset_evict_revision_rows() {
    let mut store = ScriptPacketRevisionStore::default();
    for identity in [owner(1, 10), owner(1, 11), owner(2, 10)] {
        store.observe(identity, &[]).unwrap();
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
    assert!(store.observe(identity, &[(3, 11)]).is_err());
    assert_eq!(store.owners.get(&identity), Some(&initial));

    assert!(
        store
            .commit_patch(identity, true, &[(3, 11, true)], true)
            .is_err()
    );
    assert_eq!(store.owners.get(&identity), Some(&initial));
}

#[test]
fn storage_mutation_observer_evicts_only_removed_script_owners() {
    let updated = owner(1, 10);
    let removed = owner_with_attachment(2, 10, 20, 40);
    let current = owner_with_attachment(2, 10, 20, 50);
    let mut store = ScriptPacketRevisionStore::default();
    store.observe(updated, &[]).unwrap();
    store.observe(removed, &[]).unwrap();
    store.observe(current, &[]).unwrap();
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
    let fields = FieldMapResource::from_entries(vec![
        seal_script_layout_fingerprint(FieldBlobEntry {
            network_schema_id: 0,
            type_id: 10,
            layout_fingerprint: 0,
            blob_size: 0,
            blob_alignment: 1,
            fields: Vec::new(),
            dynamic_fields: Vec::new(),
            default_blob: Vec::new(),
            dynamic_defaults: Vec::new(),
        })
        .unwrap(),
    ]);
    let layout_id = fields.script_packet_layout_id(10).unwrap();
    let stale = owner_with_attachment(1, 10, layout_id, 30);
    let current = owner_with_attachment(1, 10, layout_id, 40);
    let mut store = ScriptPacketRevisionStore::default();
    let stale_first = store.observe(stale, &[(5, 1)]).unwrap();
    let current_first = store.observe(current, &[(5, 2)]).unwrap();
    let stale_changed = store.observe(stale, &[(5, 3)]).unwrap();

    assert_eq!(stale_first.owner_revision, 1);
    assert_eq!(current_first.owner_revision, 1);
    assert_eq!(stale_changed.owner_revision, 2);
    assert_eq!(store.observe(current, &[(5, 2)]).unwrap(), current_first);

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
        store.observe(identity, &[]).unwrap();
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
    assert!(
        world
            .resource::<ScriptPacketRevisionStore>()
            .owners
            .is_empty()
    );
    assert!(
        world
            .resource::<ScriptMutationJournal>()
            .full_resync_required()
    );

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
