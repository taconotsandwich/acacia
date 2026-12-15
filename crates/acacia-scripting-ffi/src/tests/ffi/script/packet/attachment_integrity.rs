use super::support::*;

#[test]
fn commit_rejects_a_replaced_managed_attachment_with_unchanged_payload() {
    let mut fixture = Fixture::new(false);
    let initial_fixed = fixture.fixed_a();

    let prepare = exchange(&mut fixture.world, prepare_packet(fixture.owner_a, 1, 14, 512));
    assert_eq!(prepare.header().status, PacketStatus::Ok);
    let transaction_id = prepare.header().transaction_id;
    let receipt = prepare.records::<PrepareReceipt>(64, 1, "prepare receipt").unwrap()[0];
    let fetched = exchange(
        &mut fixture.world,
        transaction_header(
            Opcode::FetchPrepared,
            15,
            transaction_id,
            receipt.fetch_prepared_required_bytes as usize,
        ),
    );
    assert_eq!(fetched.header().status, PacketStatus::Ok);

    let original_attachment = fixture
        .world
        .resource::<ManagedScriptStore>()
        .get(fixture.entity, ScriptTypeId::from_raw_unchecked(TYPE_A))
        .unwrap()
        .attachment_identity();
    fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .neutralize(fixture.entity, ScriptTypeId::from_raw_unchecked(TYPE_A))
        .unwrap();
    fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .adopt_neutralized(
            fixture.entity,
            ScriptTypeId::from_raw_unchecked(TYPE_A),
            ScriptSlot::new(GCHandle(99), FfiEntity::from(fixture.entity).0, CallbackMask::NONE),
            8,
        )
        .unwrap();
    {
        let store = fixture.world.resource::<ManagedScriptStore>();
        let replacement = store
            .get(fixture.entity, ScriptTypeId::from_raw_unchecked(TYPE_A))
            .unwrap();
        assert_ne!(replacement.attachment_identity(), original_attachment);
        assert_eq!(replacement.fixed_fields(), initial_fixed);
    }

    let retirement_digest = fixture
        .world
        .resource::<PreparedTransactionRegistry>()
        .get(transaction_id)
        .unwrap()
        .transaction
        .retirement_digest();
    let rejected = exchange(
        &mut fixture.world,
        commit_packet(
            receipt.plan_digest,
            Digest128 {
                low: retirement_digest.low(),
                high: retirement_digest.high(),
            },
            transaction_id,
            16,
            0,
            &[],
        ),
    );
    assert_eq!(rejected.header().status, PacketStatus::RevisionConflict);
    assert_eq!(fixture.fixed_a(), initial_fixed);
    assert_eq!(
        fixture
            .world
            .resource::<ManagedScriptStore>()
            .get(fixture.entity, ScriptTypeId::from_raw_unchecked(TYPE_A))
            .unwrap()
            .slot()
            .gc_handle,
        99
    );
    assert!(
        fixture
            .world
            .resource::<PreparedTransactionRegistry>()
            .get(transaction_id)
            .is_ok()
    );
}

#[test]
fn commit_rejects_sibling_attachment_topology_changes_after_prepare() {
    let mut fixture = Fixture::new(true);
    fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .neutralize(fixture.entity, ScriptTypeId::from_raw_unchecked(TYPE_B))
        .unwrap();

    let prepare = exchange(&mut fixture.world, prepare_packet(fixture.owner_a, 1, 17, 512));
    assert_eq!(prepare.header().status, PacketStatus::Ok);
    let transaction_id = prepare.header().transaction_id;
    let receipt = prepare.records::<PrepareReceipt>(64, 1, "prepare receipt").unwrap()[0];
    let fetched = exchange(
        &mut fixture.world,
        transaction_header(
            Opcode::FetchPrepared,
            18,
            transaction_id,
            receipt.fetch_prepared_required_bytes as usize,
        ),
    );
    assert_eq!(fetched.header().status, PacketStatus::Ok);

    fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .adopt_neutralized(
            fixture.entity,
            ScriptTypeId::from_raw_unchecked(TYPE_B),
            ScriptSlot::new(GCHandle(22), FfiEntity::from(fixture.entity).0, CallbackMask::NONE),
            8,
        )
        .unwrap();

    let retirement_digest = fixture
        .world
        .resource::<PreparedTransactionRegistry>()
        .get(transaction_id)
        .unwrap()
        .transaction
        .retirement_digest();
    let rejected = exchange(
        &mut fixture.world,
        commit_packet(
            receipt.plan_digest,
            Digest128 {
                low: retirement_digest.low(),
                high: retirement_digest.high(),
            },
            transaction_id,
            19,
            0,
            &[],
        ),
    );
    assert_eq!(rejected.header().status, PacketStatus::RevisionConflict);
    assert!(
        fixture
            .world
            .resource::<PreparedTransactionRegistry>()
            .get(transaction_id)
            .is_ok()
    );
}

#[test]
fn prepare_preserves_reference_entries_while_a_sibling_script_is_pending() {
    let mut fixture = Fixture::new(true);
    let retained = fixture.insert_reference();
    fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .remove(fixture.entity, ScriptTypeId::from_raw_unchecked(TYPE_B))
        .unwrap();
    PendingScriptFields::register(&mut fixture.world);
    let mut pending = PendingScriptFields::default();
    pending.insert_existing_native("Packet.TestB".to_owned());
    fixture.world.add_component(fixture.entity, pending);

    let graph_revision = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .graph_revision();
    let reference_layout = fixture
        .world
        .resource::<FieldMapResource>()
        .reference_schema()
        .reference_layout_id(REFERENCE_TYPE)
        .unwrap()
        .value();

    let prepared = exchange(
        &mut fixture.world,
        prepare_adoption_packet(fixture.owner_a, 1, graph_revision, 1, reference_layout, 20),
    );
    assert_eq!(prepared.header().status, PacketStatus::Ok);
    let transaction_id = prepared.header().transaction_id;
    let receipt = prepared
        .records::<PrepareReceipt>(64, 1, "pending sibling receipt")
        .unwrap()[0];
    assert_eq!(receipt.retirement_count, 0);
    {
        let registry = fixture.world.resource::<PreparedTransactionRegistry>();
        let staged = registry.get(transaction_id).unwrap().transaction.staged_table();
        assert!(staged.get(ReferenceId::new(retained.reference_id).unwrap()).is_some());
    }

    let aborted = exchange(
        &mut fixture.world,
        transaction_header(Opcode::Abort, 21, transaction_id, 64),
    );
    assert_eq!(aborted.header().status, PacketStatus::Ok);
}

#[test]
fn prepare_preserves_roots_from_a_neutral_managed_script_entry() {
    let mut fixture = Fixture::new(true);
    let retained = fixture.insert_reference();
    fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .fixed_fields_mut(fixture.entity, ScriptTypeId::from_raw_unchecked(TYPE_B))
        .unwrap()
        .copy_from_slice(&retained.reference_id.to_le_bytes());
    fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .neutralize(fixture.entity, ScriptTypeId::from_raw_unchecked(TYPE_B))
        .unwrap();

    let graph_revision = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .graph_revision();
    let reference_layout = fixture
        .world
        .resource::<FieldMapResource>()
        .reference_schema()
        .reference_layout_id(REFERENCE_TYPE)
        .unwrap()
        .value();

    let prepared = exchange(
        &mut fixture.world,
        prepare_adoption_packet(fixture.owner_a, 1, graph_revision, 1, reference_layout, 22),
    );
    assert_eq!(prepared.header().status, PacketStatus::Ok);
    let transaction_id = prepared.header().transaction_id;
    let receipt = prepared
        .records::<PrepareReceipt>(64, 1, "neutral sibling receipt")
        .unwrap()[0];
    assert_eq!(receipt.retirement_count, 0);
    {
        let registry = fixture.world.resource::<PreparedTransactionRegistry>();
        let staged = registry.get(transaction_id).unwrap().transaction.staged_table();
        assert!(staged.get(ReferenceId::new(retained.reference_id).unwrap()).is_some());
    }

    let aborted = exchange(
        &mut fixture.world,
        transaction_header(Opcode::Abort, 23, transaction_id, 64),
    );
    assert_eq!(aborted.header().status, PacketStatus::Ok);
}

#[test]
fn prepare_rejects_unattached_script_sources() {
    let mut fixture = Fixture::new(false);
    let stale_owner = fixture.owner_a;
    fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .neutralize(fixture.entity, ScriptTypeId::from_raw_unchecked(TYPE_A))
        .unwrap();
    {
        let store = fixture.world.resource::<ManagedScriptStore>();
        let neutralized = store
            .get(fixture.entity, ScriptTypeId::from_raw_unchecked(TYPE_A))
            .unwrap();
        assert_eq!(neutralized.slot().gc_handle, 0);
        assert_eq!(neutralized.attachment_identity(), 0);
    }

    let neutralized_prepare = exchange(&mut fixture.world, prepare_packet(stale_owner, 1, 24, 512));
    assert_eq!(neutralized_prepare.header().status, PacketStatus::NotFound);
    assert_eq!(response_detail(&neutralized_prepare), "script source is not attached");

    let placeholder_entity = fixture.world.spawn();
    let placeholder_bits = FfiEntity::from(placeholder_entity).0;
    fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .insert(
            placeholder_entity,
            ScriptTypeId::from_raw_unchecked(TYPE_A),
            ManagedScriptEntry::new(
                ScriptSlot::new(GCHandle(0), placeholder_bits, CallbackMask::NONE),
                vec![0; 8],
            ),
            8,
        )
        .unwrap();
    let layout_a = fixture
        .world
        .resource::<FieldMapResource>()
        .script_packet_layout_id(TYPE_A)
        .unwrap();
    let placeholder_owner = OwnerKey::script(placeholder_bits, TYPE_A, layout_a, 1).unwrap();

    let placeholder_prepare = exchange(&mut fixture.world, prepare_packet(placeholder_owner, 1, 25, 512));
    assert_eq!(placeholder_prepare.header().status, PacketStatus::NotFound);
    assert_eq!(response_detail(&placeholder_prepare), "script source is not attached");
}
