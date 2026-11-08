use super::support::*;

#[test]
fn absent_table_transactions_lock_the_entity_across_script_types() {
    let mut fixture = Fixture::new(true);

    let first = exchange(
        &mut fixture.world,
        prepare_packet(fixture.owner_a, 1, 1, 512),
    );
    assert_eq!(first.header().status, PacketStatus::Ok);
    assert_ne!(first.header().transaction_id, 0);
    assert!(
        fixture
            .world
            .get_component::<ScriptReferenceTable>(fixture.entity)
            .is_none()
    );

    let second = exchange(
        &mut fixture.world,
        prepare_packet(fixture.owner_b.unwrap(), 1, 2, 512),
    );
    assert_eq!(second.header().status, PacketStatus::TransactionState);
    assert_eq!(second.header().transaction_id, 0);

    let aborted = exchange(
        &mut fixture.world,
        transaction_header(Opcode::Abort, 3, first.header().transaction_id, 64),
    );
    assert_eq!(aborted.header().status, PacketStatus::Ok);
    let retry = exchange(
        &mut fixture.world,
        prepare_packet(fixture.owner_b.unwrap(), 1, 4, 512),
    );
    assert_eq!(retry.header().status, PacketStatus::Ok);
}

#[test]
fn canonical_no_table_transaction_retries_fetch_and_commits_atomically() {
    let mut fixture = Fixture::new(false);
    let initial_epoch = fixture.world.resource::<ScriptStorageEpoch>().get();
    let initial_fixed = fixture.fixed_a();

    let prepare = exchange(
        &mut fixture.world,
        prepare_packet(fixture.owner_a, 1, 10, 512),
    );
    assert_eq!(prepare.header().status, PacketStatus::Ok);
    assert_eq!(prepare.header().used_bytes, 112);
    assert_eq!(prepare.header().payload_offset, 0);
    let transaction_id = prepare.header().transaction_id;
    let receipt = prepare
        .records::<PrepareReceipt>(64, 1, "prepare receipt")
        .unwrap()[0];
    assert_eq!(receipt.adoption_count, 0);
    assert_eq!(receipt.retirement_count, 0);
    assert_eq!(receipt.fetch_prepared_required_bytes, 96);
    assert_eq!(receipt.expiry_dispatch_serial, DISPATCH_SERIAL);
    assert_eq!(fixture.fixed_a(), initial_fixed);
    assert!(
        fixture
            .world
            .get_component::<ScriptReferenceTable>(fixture.entity)
            .is_none()
    );

    let too_small = exchange(
        &mut fixture.world,
        transaction_header(Opcode::FetchPrepared, 11, transaction_id, 64),
    );
    assert_eq!(too_small.header().status, PacketStatus::BufferTooSmall);
    assert_eq!(too_small.header().used_bytes, 64);
    assert_eq!(too_small.header().required_bytes, 96);
    assert_eq!(
        fixture
            .world
            .resource::<PreparedTransactionRegistry>()
            .get(transaction_id)
            .unwrap()
            .transaction
            .state(),
        PreparedTransactionState::Prepared
    );

    let fetched = exchange(
        &mut fixture.world,
        transaction_header(
            Opcode::FetchPrepared,
            12,
            transaction_id,
            receipt.fetch_prepared_required_bytes as usize,
        ),
    );
    assert_eq!(fetched.header().status, PacketStatus::Ok);
    assert_eq!(fetched.header().used_bytes, 96);
    assert_eq!(fetched.header().payload_offset, 0);
    assert_eq!(fetched.header().payload_length, 0);
    let plan = fetched
        .records::<PreparedPlanHeader>(64, 1, "prepared plan")
        .unwrap()[0];
    assert_eq!(plan.plan_digest, receipt.plan_digest);
    assert_eq!(plan.adoption_count, 0);
    assert_eq!(plan.retirement_count, 0);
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
            13,
            0,
            &[],
        ),
    );
    assert_eq!(committed.header().status, PacketStatus::Ok);
    assert_eq!(committed.header().used_bytes, 112);
    let commit = committed
        .records::<CommitReceipt>(64, 1, "commit receipt")
        .unwrap()[0];
    assert_eq!(commit.owner_revision, 1);
    assert_eq!(commit.fixed_revision, 1);
    assert_eq!(commit.graph_revision, 1);
    assert_eq!(commit.table_owner_id, 0);
    assert_eq!(commit.adopted_count, 0);
    assert_eq!(commit.retired_count, 0);
    assert_eq!(committed.header().storage_epoch, initial_epoch);
    assert_eq!(fixture.fixed_a(), initial_fixed);
    assert!(
        fixture
            .world
            .get_component::<ScriptReferenceTable>(fixture.entity)
            .is_none()
    );
}

#[test]
fn active_reference_transaction_blocks_non_reference_patches_until_abort() {
    let mut fixture = Fixture::new(false);
    let reference_owner = fixture.insert_reference();
    let table = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap();
    let graph_revision = table.graph_revision();
    let table_owner_id = table.owner().get();
    drop(table);

    let prepared = exchange(
        &mut fixture.world,
        prepare_patch_packet(
            fixture.owner_a,
            1,
            graph_revision,
            table_owner_id,
            2,
            1,
            0u64.to_le_bytes().to_vec(),
            14,
            512,
        ),
    );
    assert_eq!(prepared.header().status, PacketStatus::Ok);
    let transaction_id = prepared.header().transaction_id;
    let storage_epoch = fixture.world.resource::<ScriptStorageEpoch>().get();

    let script_patch = exchange(
        &mut fixture.world,
        patch_packet(fixture.owner_a, 1, 3, 1, &[1, 0, 0, 0, b'x'], 15),
    );
    assert_eq!(script_patch.header().status, PacketStatus::TransactionState);
    assert!(fixture.dynamic_a().is_none());
    assert_eq!(
        fixture.world.resource::<ScriptStorageEpoch>().get(),
        storage_epoch
    );

    let reference_patch = exchange(
        &mut fixture.world,
        patch_packet(reference_owner, 1, 1, 1, &42i32.to_le_bytes(), 16),
    );
    assert_eq!(
        reference_patch.header().status,
        PacketStatus::TransactionState
    );
    assert_eq!(
        fixture
            .world
            .get_component::<ScriptReferenceTable>(fixture.entity)
            .unwrap()
            .get(ReferenceId::new(reference_owner.reference_id).unwrap())
            .unwrap()
            .fixed(),
        &[0; 16]
    );
    assert_eq!(
        fixture.world.resource::<ScriptStorageEpoch>().get(),
        storage_epoch
    );

    let aborted = exchange(
        &mut fixture.world,
        transaction_header(Opcode::Abort, 17, transaction_id, 64),
    );
    assert_eq!(aborted.header().status, PacketStatus::Ok);

    let retry = exchange(
        &mut fixture.world,
        patch_packet(fixture.owner_a, 1, 3, 1, &[1, 0, 0, 0, b'x'], 18),
    );
    assert_eq!(retry.header().status, PacketStatus::Ok);
}
