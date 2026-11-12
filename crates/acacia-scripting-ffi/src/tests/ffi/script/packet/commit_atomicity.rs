use super::support::*;

#[test]
fn rejected_commit_is_abortable_and_preserves_world_handles_revisions_and_epoch() {
    let mut fixture = Fixture::new(false);
    let reference_layout = fixture
        .world
        .resource::<FieldMapResource>()
        .reference_schema()
        .reference_layout_id(REFERENCE_TYPE)
        .unwrap()
        .get();
    let initial_epoch = fixture.world.resource::<ScriptStorageEpoch>().get();
    let initial_fixed = fixture.fixed_a();

    let prepared = exchange(
        &mut fixture.world,
        prepare_adoption_packet(fixture.owner_a, 1, 1, 1, reference_layout, 450),
    );
    let transaction_id = prepared.header().transaction_id;
    let receipt = prepared
        .records::<PrepareReceipt>(64, 1, "rejected prepare receipt")
        .unwrap()[0];
    let fetched = exchange(
        &mut fixture.world,
        transaction_header(
            Opcode::FetchPrepared,
            451,
            transaction_id,
            receipt.fetch_prepared_required_bytes as usize,
        ),
    );
    let plan = fetched
        .records::<PreparedPlanHeader>(64, 1, "rejected prepared plan")
        .unwrap()[0];
    let adoption = fetched
        .records::<AdoptionIdentity>(
            plan.adoptions_offset,
            plan.adoption_count,
            "rejected adoption identity",
        )
        .unwrap()[0];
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
            452,
            0,
            &[CommitHandleRecord {
                local_reference_id: adoption.local_reference_id,
                flags: 0,
                gc_handle: 0xbeef,
                table_owner_id: adoption.table_owner_id,
                final_reference_id: adoption.final_reference_id,
                concrete_type_id: adoption.concrete_type_id,
                layout_id: adoption.layout_id + 1,
            }],
        ),
    );
    assert_eq!(rejected.header().status, PacketStatus::HandleRejected);
    assert_eq!(
        fixture
            .world
            .resource::<PreparedTransactionRegistry>()
            .get(transaction_id)
            .unwrap()
            .transaction
            .state(),
        PreparedTransactionState::Fetched
    );
    assert_eq!(fixture.fixed_a(), initial_fixed);
    assert!(
        fixture
            .world
            .get_component::<ScriptReferenceTable>(fixture.entity)
            .is_none()
    );
    assert_eq!(
        fixture.world.resource::<ScriptStorageEpoch>().get(),
        initial_epoch
    );
    assert!(drain_mutations(&mut fixture.world).is_empty());
    let aborted = exchange(
        &mut fixture.world,
        transaction_header(Opcode::Abort, 453, transaction_id, 64),
    );
    assert_eq!(aborted.header().status, PacketStatus::Ok);
    assert!(drain_mutations(&mut fixture.world).is_empty());
}

#[test]
fn created_table_commit_writes_fixed_and_dynamic_sources_before_archetype_move() {
    let mut fixture = Fixture::new(false);
    let reference_layout = fixture
        .world
        .resource::<FieldMapResource>()
        .reference_schema()
        .reference_layout_id(REFERENCE_TYPE)
        .unwrap()
        .get();

    let prepared = exchange(
        &mut fixture.world,
        prepare_fixed_and_dynamic_adoption_packet(fixture.owner_a, reference_layout, 470),
    );
    assert_eq!(
        prepared.header().status,
        PacketStatus::Ok,
        "{}",
        response_detail(&prepared)
    );
    let transaction_id = prepared.header().transaction_id;
    let receipt = prepared
        .records::<PrepareReceipt>(64, 1, "fixed/dynamic prepare receipt")
        .unwrap()[0];
    assert_eq!(fixture.fixed_a(), vec![0; 8]);
    assert_eq!(fixture.dynamic_a(), None);
    assert!(
        fixture
            .world
            .get_component::<ScriptReferenceTable>(fixture.entity)
            .is_none()
    );

    let fetched = exchange(
        &mut fixture.world,
        transaction_header(
            Opcode::FetchPrepared,
            471,
            transaction_id,
            receipt.fetch_prepared_required_bytes as usize,
        ),
    );
    let plan = fetched
        .records::<PreparedPlanHeader>(64, 1, "fixed/dynamic prepared plan")
        .unwrap()[0];
    let adoption = fetched
        .records::<AdoptionIdentity>(
            plan.adoptions_offset,
            plan.adoption_count,
            "fixed/dynamic adoption",
        )
        .unwrap()[0];
    let retirement_digest = fixture
        .world
        .resource::<PreparedTransactionRegistry>()
        .get(transaction_id)
        .unwrap()
        .transaction
        .retirement_digest();
    let committed = exchange(
        &mut fixture.world,
        commit_packet(
            receipt.plan_digest,
            Digest128 {
                low: retirement_digest.low(),
                high: retirement_digest.high(),
            },
            transaction_id,
            472,
            0,
            &[CommitHandleRecord {
                local_reference_id: adoption.local_reference_id,
                flags: 0,
                gc_handle: 0xcafe,
                table_owner_id: adoption.table_owner_id,
                final_reference_id: adoption.final_reference_id,
                concrete_type_id: adoption.concrete_type_id,
                layout_id: adoption.layout_id,
            }],
        ),
    );
    assert_eq!(committed.header().status, PacketStatus::Ok);
    let expected = adoption.final_reference_id.to_le_bytes().to_vec();
    assert_eq!(fixture.fixed_a(), expected);
    assert_eq!(fixture.dynamic_a(), Some(expected));
    assert!(
        fixture
            .world
            .get_component::<ScriptReferenceTable>(fixture.entity)
            .unwrap()
            .get(acacia_scripting_core::ReferenceId::new(adoption.final_reference_id).unwrap())
            .is_some()
    );
}
