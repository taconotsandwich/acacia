use super::*;
use crate::replication::script::decode_script_snapshot;

/// `batch` with only those fields of its scripts whose number is in `kept`.
pub(super) fn keep_fields(
    catalog: &ScriptReplicationCatalog,
    batch: &EcsIrSnapshotBatch,
    kept: &[u32],
) -> EcsIrSnapshotBatch {
    let scripts = batch
        .scripts()
        .iter()
        .map(|encoded| {
            let whole = decode_script_snapshot(catalog, encoded).unwrap();
            let mut fields = whole.fields().to_vec();
            fields.retain(|field| kept.contains(&field.field_id().get()));
            assert_eq!(fields.len(), kept.len());
            let partial = ScriptSnapshot::try_new(
                whole.entity(),
                whole.script_type_id(),
                whole.layout_id(),
                whole.network_schema_id(),
                fields,
                None,
            )
            .unwrap();
            encode_script_snapshot(catalog, &partial).unwrap()
        })
        .collect();
    EcsIrSnapshotBatch::new(
        batch.sequence(),
        batch.time(),
        batch.spawns().to_vec(),
        Vec::new(),
        Vec::new(),
        scripts,
    )
    .unwrap()
}

#[test]
fn a_partial_script_writes_its_fields_and_leaves_the_others() {
    let mut fixture = Fixture::new();
    let initial = fixture.snapshot_batch(1);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
        .unwrap();
    let entity = fixture
        .world
        .resource::<NetworkEntityMappings>()
        .resolve(fixture.peer, fixture.network_id)
        .unwrap();
    for (sequence, field, health, name) in [(2, 1, 5, "local"), (3, 2, 7, "Acacia")] {
        let scripts = fixture.world.resource_mut::<ManagedScriptStore>();
        scripts
            .fixed_fields_mut(entity, ScriptTypeId::from_raw_unchecked(SCRIPT_TYPE_ID))
            .unwrap()
            .copy_from_slice(&7_i32.to_le_bytes());
        scripts.dynamic_fields_mut(entity).unwrap().set(
            SCRIPT_TYPE_ID,
            "Name".to_owned(),
            DynamicFieldValue::binary(string_payload("local")),
        );
        let whole = fixture.snapshot_batch_with_health(sequence, 5, false);
        let partial = keep_fields(&fixture.catalog, &whole, &[field]);
        fixture
            .client
            .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &partial)
            .unwrap();
        assert_eq!(
            managed_fixed_fields(&fixture.world, entity, SCRIPT_TYPE_ID),
            i32::to_le_bytes(health)
        );
        let scripts = fixture.world.resource::<ManagedScriptStore>();
        let fields = scripts.dynamic_fields(entity).unwrap();
        assert_eq!(fields.get(SCRIPT_TYPE_ID, "Name").unwrap().bytes, string_payload(name));
    }
}

#[test]
fn a_partial_script_is_refused_for_an_entity_the_client_does_not_have() {
    let mut fixture = Fixture::new();
    let batch = keep_fields(&fixture.catalog, &fixture.snapshot_batch(1), &[1]);
    let refusal = fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &batch);
    assert!(matches!(
        refusal,
        Err(EcsIrClientApplyError::IncompleteScript { entity, script_type_id: SCRIPT_TYPE_ID, field_id })
            if entity == fixture.network_id && field_id.get() == 2
    ));
    assert_eq!(fixture.world.alive_count(), 0);
    assert_eq!(fixture.client.last_applied(fixture.peer), None);
}

#[test]
fn a_partial_script_is_refused_beside_another_script_of_its_entity() {
    let mut fixture = ReferenceFixture::new();
    let initial = fixture.batch(1, &[REFERENCE_SCRIPT_A], true);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
        .unwrap();
    let whole = fixture.batch(2, &[REFERENCE_SCRIPT_B], false);
    let partial = keep_fields(&fixture.catalog, &whole, &[]);
    let refusal = fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &partial);
    assert!(matches!(
        refusal,
        Err(EcsIrClientApplyError::IncompleteScript { entity, script_type_id: REFERENCE_SCRIPT_B, field_id })
            if entity == fixture.network_id && field_id.get() == 1
    ));
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &whole)
        .unwrap();
}

#[test]
fn a_partial_script_without_its_references_keeps_them() {
    let mut fixture = ReferenceFixture::new();
    let initial = fixture.batch(1, &[REFERENCE_SCRIPT_A], true);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &initial)
        .unwrap();
    let entity = fixture
        .world
        .resource::<NetworkEntityMappings>()
        .resolve(fixture.peer, fixture.network_id)
        .unwrap();
    let local = fixture.local_rid(entity, REFERENCE_SCRIPT_A);
    let whole = fixture.batch(2, &[REFERENCE_SCRIPT_A], false);
    let partial = keep_fields(&fixture.catalog, &whole, &[]);
    fixture
        .client
        .apply_snapshot(&mut fixture.world, fixture.peer, &fixture.catalog, &partial)
        .unwrap();
    assert_eq!(fixture.local_rid(entity, REFERENCE_SCRIPT_A), local);
    let table = fixture.world.get_component::<ScriptReferenceTable>(entity).unwrap();
    assert!(table.get(local).is_some());
    assert_eq!(
        fixture.client.reference_mappings[&fixture.peer][&fixture.network_id]
            .resolve(NetworkReferenceId::new(700).unwrap()),
        Some(local)
    );
}
