use super::support::*;

#[test]
fn stale_script_attachment_owner_is_rejected_by_fetch_patch_and_prepare() {
    let mut fixture = Fixture::new(false);
    let stale_owner = fixture.owner_a;
    let replacement_fixed = vec![0x5a; 8];
    let entity_bits = FfiEntity::from(fixture.entity).0;
    {
        let store = fixture.world.resource_mut::<ManagedScriptStore>();
        store.remove(fixture.entity, ScriptTypeId(TYPE_A)).unwrap();
        store
            .insert(
                fixture.entity,
                ScriptTypeId(TYPE_A),
                ManagedScriptEntry::new(
                    ScriptSlot::new(GCHandle(0xbeef), entity_bits, CallbackMask::NONE),
                    replacement_fixed.clone(),
                ),
                8,
            )
            .unwrap();
    }
    let replacement_identity = fixture
        .world
        .resource::<ManagedScriptStore>()
        .get(fixture.entity, ScriptTypeId(TYPE_A))
        .unwrap()
        .attachment_identity();
    assert_ne!(replacement_identity, stale_owner.table_owner_id);

    let world_ptr = &mut fixture.world as *mut World;
    let _guard = enter_world_ptr(world_ptr).unwrap();
    let fetched = exchange(fetch_packet(
        stale_owner,
        0,
        FETCH_FLAG_METADATA_ONLY,
        &[],
        524,
        512,
    ));
    assert_eq!(fetched.header().status, PacketStatus::IdentityMismatch);

    let patched = exchange(patch_packet(stale_owner, 1, 1, 1, &[1, 0, 0, 0], 525));
    assert_eq!(patched.header().status, PacketStatus::IdentityMismatch);

    let prepared = exchange(prepare_packet(stale_owner, 1, 526, 512));
    assert_eq!(prepared.header().status, PacketStatus::IdentityMismatch);

    let store = fixture.world.resource::<ManagedScriptStore>();
    let replacement = store.get(fixture.entity, ScriptTypeId(TYPE_A)).unwrap();
    assert_eq!(replacement.attachment_identity(), replacement_identity);
    assert_eq!(replacement.fixed_fields(), replacement_fixed);
    assert_eq!(replacement.slot().gc_handle, 0xbeef);
}

#[test]
fn patch_script_and_reference_responses_are_exact_and_failures_are_atomic() {
    let mut fixture = Fixture::new(false);
    let reference_owner = fixture.insert_reference();
    let initial_epoch = fixture.world.resource::<ScriptStorageEpoch>().get();
    let world_ptr = &mut fixture.world as *mut World;
    let _guard = enter_world_ptr(world_ptr).unwrap();

    let label = vec![1, 0, 0, 0, b'x'];
    let patched = exchange(patch_packet(fixture.owner_a, 1, 3, 1, &label, 540));
    assert_eq!(patched.header().status, PacketStatus::Ok);
    assert_eq!(patched.header().used_bytes, 160);
    let revision = patched
        .records::<OwnerRevisionRecord>(64, 1, "script patch revision")
        .unwrap()[0];
    assert_eq!(revision.owner_revision, 2);
    assert_eq!(revision.fixed_revision, 1);
    assert_eq!(
        (revision.patch_results_offset, revision.patch_result_count),
        (144, 1)
    );
    let result = patched
        .records::<PatchResult>(144, 1, "script patch result")
        .unwrap()[0];
    assert_eq!(result.field_id, 3);
    assert_eq!(result.field_revision, 2);
    let mut expected_result = [0; 16];
    result.encode(&mut expected_result).unwrap();
    assert_eq!(&patched.bytes()[144..160], &expected_result);
    assert_eq!(
        fixture
            .world
            .resource::<ManagedScriptStore>()
            .dynamic_fields(fixture.entity)
            .unwrap()
            .get(TYPE_A, "Label")
            .unwrap()
            .bytes,
        label
    );
    let changed_epoch = patched.header().storage_epoch;
    assert!(changed_epoch > initial_epoch);
    assert_eq!(
        drain_mutations(&mut fixture.world).fields,
        vec![ScriptFieldMutation {
            owner: fixture.owner_a,
            field_id: 3,
        }]
    );

    let no_op = exchange(patch_packet(fixture.owner_a, 2, 3, 2, &label, 541));
    let no_op_revision = no_op
        .records::<OwnerRevisionRecord>(64, 1, "no-op patch revision")
        .unwrap()[0];
    assert_eq!(no_op_revision.owner_revision, 2);
    assert_eq!(no_op.header().storage_epoch, changed_epoch);

    let stale = exchange(patch_packet(
        fixture.owner_a,
        1,
        3,
        2,
        &[1, 0, 0, 0, b'y'],
        542,
    ));
    assert_eq!(stale.header().status, PacketStatus::RevisionConflict);
    assert_ne!(stale.header().flags & PACKET_FLAG_FATAL, 0);
    assert_eq!(
        fixture
            .world
            .resource::<ManagedScriptStore>()
            .dynamic_fields(fixture.entity)
            .unwrap()
            .get(TYPE_A, "Label")
            .unwrap()
            .bytes,
        label
    );
    assert_eq!(
        fixture.world.resource::<ScriptStorageEpoch>().get(),
        changed_epoch
    );

    let rid_rejected = exchange(patch_packet(
        fixture.owner_a,
        2,
        2,
        1,
        &0u64.to_le_bytes(),
        543,
    ));
    assert_eq!(rid_rejected.header().status, PacketStatus::InvalidPacket);
    assert_eq!(
        fixture.world.resource::<ScriptStorageEpoch>().get(),
        changed_epoch
    );
    assert!(drain_mutations(&mut fixture.world).is_empty());

    let reference_graph = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .graph_revision();
    let reference_patch = exchange(patch_packet(
        reference_owner,
        1,
        1,
        1,
        &42i32.to_le_bytes(),
        544,
    ));
    assert_eq!(reference_patch.header().status, PacketStatus::Ok);
    assert_eq!(reference_patch.header().used_bytes, 160);
    let reference_revision = reference_patch
        .records::<OwnerRevisionRecord>(64, 1, "reference patch revision")
        .unwrap()[0];
    assert_eq!(reference_revision.owner_revision, 2);
    assert_eq!(reference_revision.fixed_revision, 2);
    assert_eq!(reference_revision.graph_revision, reference_graph);
    let table = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap();
    let entry = table
        .get(acacia_scripting_core::ReferenceId::new(reference_owner.reference_id).unwrap())
        .unwrap();
    assert_eq!(&entry.fixed()[..4], &42i32.to_le_bytes());
    drop(table);
    assert_eq!(
        drain_mutations(&mut fixture.world).fields,
        vec![ScriptFieldMutation {
            owner: reference_owner,
            field_id: 1,
        }]
    );

    let before_limit_epoch = fixture.world.resource::<ScriptStorageEpoch>().get();
    let before_limit_fixed = fixture.fixed_a();
    let before_limit_dynamic = fixture
        .world
        .resource::<ManagedScriptStore>()
        .dynamic_fields(fixture.entity)
        .unwrap()
        .get(TYPE_A, "Label")
        .unwrap()
        .bytes
        .clone();
    let limited = exchange(patch_limit_packet(fixture.owner_a, 545));
    assert_eq!(limited.header().status, PacketStatus::LimitExceeded);
    assert_eq!(fixture.fixed_a(), before_limit_fixed);
    let after_limit_dynamic = {
        let store = fixture.world.resource::<ManagedScriptStore>();
        store
            .dynamic_fields(fixture.entity)
            .unwrap()
            .get(TYPE_A, "Label")
            .unwrap()
            .bytes
            .clone()
    };
    assert_eq!(after_limit_dynamic, before_limit_dynamic);
    let after_limit_epoch = fixture.world.resource::<ScriptStorageEpoch>().get();
    assert_eq!(after_limit_epoch, before_limit_epoch);
    assert!(drain_mutations(&mut fixture.world).is_empty());

    let mut values = 1i32.to_le_bytes().to_vec();
    values.extend_from_slice(&7i32.to_le_bytes());
    let collection = exchange(patch_packet(fixture.owner_a, 2, 4, 1, &values, 546));
    assert_eq!(collection.header().status, PacketStatus::Ok);
    assert_eq!(
        drain_mutations(&mut fixture.world).fields,
        vec![ScriptFieldMutation {
            owner: fixture.owner_a,
            field_id: 4,
        }]
    );
}

#[test]
fn mutations_for_two_script_types_on_one_entity_remain_isolated() {
    let mut fixture = Fixture::new(true);
    let owner_b = fixture.owner_b.unwrap();
    let world_ptr = &mut fixture.world as *mut World;
    let _guard = enter_world_ptr(world_ptr).unwrap();

    let first_label = vec![1, 0, 0, 0, b'a'];
    let second_label = vec![1, 0, 0, 0, b'b'];
    assert_eq!(
        exchange(patch_packet(fixture.owner_a, 1, 3, 1, &first_label, 547))
            .header()
            .status,
        PacketStatus::Ok
    );
    assert_eq!(
        exchange(patch_packet(owner_b, 1, 3, 1, &second_label, 548))
            .header()
            .status,
        PacketStatus::Ok
    );

    let batch = drain_mutations(&mut fixture.world);
    assert_eq!(batch.fields.len(), 2);
    assert!(batch.fields.contains(&ScriptFieldMutation {
        owner: fixture.owner_a,
        field_id: 3,
    }));
    assert!(batch.fields.contains(&ScriptFieldMutation {
        owner: owner_b,
        field_id: 3,
    }));
}
