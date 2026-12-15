use super::support::*;

#[test]
fn adoption_reference_mutation_and_retirement_commit_only_at_commit() {
    let mut fixture = Fixture::new(false);
    let reference_layout = fixture
        .world
        .resource::<FieldMapResource>()
        .reference_schema()
        .reference_layout_id(REFERENCE_TYPE)
        .unwrap()
        .value();
    let initial_epoch = fixture.world.resource::<ScriptStorageEpoch>().get();

    let prepared = exchange(
        &mut fixture.world,
        prepare_adoption_packet(fixture.owner_a, 1, 1, 1, reference_layout, 400),
    );
    assert_eq!(
        prepared.header().status,
        PacketStatus::Ok,
        "{}",
        response_detail(&prepared)
    );
    let adoption_transaction = prepared.header().transaction_id;
    let receipt = prepared
        .records::<PrepareReceipt>(64, 1, "adoption prepare receipt")
        .unwrap()[0];
    assert_eq!(receipt.adoption_count, 1);
    assert_eq!(receipt.retirement_count, 0);
    assert_eq!(fixture.fixed_a(), vec![0; 8]);
    assert!(
        fixture
            .world
            .get_component::<ScriptReferenceTable>(fixture.entity)
            .is_none()
    );
    assert_eq!(fixture.world.resource::<ScriptStorageEpoch>().get(), initial_epoch);
    assert!(drain_mutations(&mut fixture.world).is_empty());

    let fetched = exchange(
        &mut fixture.world,
        transaction_header(
            Opcode::FetchPrepared,
            401,
            adoption_transaction,
            receipt.fetch_prepared_required_bytes as usize,
        ),
    );
    assert_eq!(fetched.header().status, PacketStatus::Ok);
    let plan = fetched
        .records::<PreparedPlanHeader>(64, 1, "adoption prepared plan")
        .unwrap()[0];
    assert_eq!(plan.adoption_count, 1);
    assert_eq!(plan.retirement_count, 0);
    assert_eq!(plan.adoptions_offset, 96);
    assert_eq!(fetched.header().payload_offset, 96);
    let adoption = fetched
        .records::<AdoptionIdentity>(plan.adoptions_offset, plan.adoption_count, "adoption identities")
        .unwrap()[0];
    assert_eq!(adoption.local_reference_id, 1);
    assert_eq!(adoption.concrete_type_id, REFERENCE_TYPE);
    assert_eq!(adoption.layout_id, reference_layout);
    assert_ne!(adoption.table_owner_id, 0);
    assert_ne!(adoption.final_reference_id, 0);
    assert!(
        fixture
            .world
            .get_component::<ScriptReferenceTable>(fixture.entity)
            .is_none()
    );

    let retirement_digest = fixture
        .world
        .resource::<PreparedTransactionRegistry>()
        .get(adoption_transaction)
        .unwrap()
        .transaction
        .retirement_digest();
    let candidate_handle = 0xabc0_u64;
    let handle = CommitHandleRecord {
        local_reference_id: adoption.local_reference_id,
        flags: 0,
        gc_handle: candidate_handle,
        table_owner_id: adoption.table_owner_id,
        final_reference_id: adoption.final_reference_id,
        concrete_type_id: adoption.concrete_type_id,
        layout_id: adoption.layout_id,
    };
    let committed = exchange(
        &mut fixture.world,
        commit_packet(
            receipt.plan_digest,
            Digest128 {
                low: retirement_digest.low(),
                high: retirement_digest.high(),
            },
            adoption_transaction,
            402,
            0,
            &[handle],
        ),
    );
    assert_eq!(committed.header().status, PacketStatus::Ok);
    let commit = committed
        .records::<CommitReceipt>(64, 1, "adoption commit receipt")
        .unwrap()[0];
    assert_eq!(commit.owner_revision, 2);
    assert_eq!(commit.fixed_revision, 2);
    assert_eq!(commit.table_owner_id, adoption.table_owner_id);
    assert_eq!(commit.adopted_count, 1);
    assert_eq!(commit.retired_count, 0);
    assert_eq!(
        u64::from_le_bytes(fixture.fixed_a().try_into().unwrap()),
        adoption.final_reference_id
    );
    let table = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap();
    assert_eq!(table.owner().value(), adoption.table_owner_id);
    assert_eq!(
        table
            .get(acacia_script_fields::ReferenceId::new(adoption.final_reference_id).unwrap())
            .unwrap()
            .gc_handle()
            .0,
        candidate_handle
    );
    let adoption_epoch = fixture.world.resource::<ScriptStorageEpoch>().get();
    assert!(adoption_epoch > initial_epoch);
    drop(table);
    assert_eq!(
        drain_mutations(&mut fixture.world).fields,
        vec![ScriptFieldMutation {
            owner: fixture.owner_a,
            field_id: 1,
        }]
    );

    let reference_owner = OwnerKey::reference(
        fixture.owner_a.entity_bits,
        REFERENCE_TYPE,
        reference_layout,
        adoption.table_owner_id,
        adoption.final_reference_id,
    )
    .unwrap();
    let graph_revision = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .graph_revision();
    let external_self = (1u64 << 63) | adoption.final_reference_id;
    let reference_prepare = exchange(
        &mut fixture.world,
        prepare_patch_packet(
            reference_owner,
            1,
            graph_revision,
            adoption.table_owner_id,
            2,
            1,
            external_self.to_le_bytes().to_vec(),
            403,
            512,
        ),
    );
    assert_eq!(reference_prepare.header().status, PacketStatus::Ok);
    let reference_transaction = reference_prepare.header().transaction_id;
    let reference_receipt = reference_prepare
        .records::<PrepareReceipt>(64, 1, "reference prepare receipt")
        .unwrap()[0];
    assert_eq!(reference_receipt.adoption_count, 0);
    assert_eq!(reference_receipt.retirement_count, 0);
    let source_before = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .get(acacia_script_fields::ReferenceId::new(adoption.final_reference_id).unwrap())
        .unwrap()
        .fixed()
        .to_vec();
    assert_eq!(&source_before[8..16], &[0; 8]);
    let reference_plan = exchange(
        &mut fixture.world,
        transaction_header(
            Opcode::FetchPrepared,
            404,
            reference_transaction,
            reference_receipt.fetch_prepared_required_bytes as usize,
        ),
    );
    assert_eq!(reference_plan.header().status, PacketStatus::Ok);
    let reference_retirement_digest = fixture
        .world
        .resource::<PreparedTransactionRegistry>()
        .get(reference_transaction)
        .unwrap()
        .transaction
        .retirement_digest();
    let reference_commit = exchange(
        &mut fixture.world,
        commit_packet(
            reference_receipt.plan_digest,
            Digest128 {
                low: reference_retirement_digest.low(),
                high: reference_retirement_digest.high(),
            },
            reference_transaction,
            405,
            0,
            &[],
        ),
    );
    assert_eq!(reference_commit.header().status, PacketStatus::Ok);
    let reference_commit = reference_commit
        .records::<CommitReceipt>(64, 1, "reference commit receipt")
        .unwrap()[0];
    assert_eq!(reference_commit.owner_revision, 2);
    assert_eq!(reference_commit.fixed_revision, 2);
    let table = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap();
    let source = table
        .get(acacia_script_fields::ReferenceId::new(adoption.final_reference_id).unwrap())
        .unwrap();
    assert_eq!(
        u64::from_le_bytes(source.fixed()[8..16].try_into().unwrap()),
        adoption.final_reference_id
    );
    let reference_epoch = fixture.world.resource::<ScriptStorageEpoch>().get();
    assert!(reference_epoch > adoption_epoch);
    drop(table);
    assert_eq!(
        drain_mutations(&mut fixture.world).fields,
        vec![ScriptFieldMutation {
            owner: reference_owner,
            field_id: 2,
        }]
    );

    let retirement_graph_revision = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .graph_revision();
    let retirement_prepare = exchange(
        &mut fixture.world,
        prepare_patch_packet(
            fixture.owner_a,
            2,
            retirement_graph_revision,
            0,
            1,
            2,
            0u64.to_le_bytes().to_vec(),
            406,
            512,
        ),
    );
    assert_eq!(retirement_prepare.header().status, PacketStatus::Ok);
    let retirement_transaction = retirement_prepare.header().transaction_id;
    let retirement_receipt = retirement_prepare
        .records::<PrepareReceipt>(64, 1, "retirement prepare receipt")
        .unwrap()[0];
    assert_eq!(retirement_receipt.adoption_count, 0);
    assert_eq!(retirement_receipt.retirement_count, 1);
    assert_eq!(
        u64::from_le_bytes(fixture.fixed_a().try_into().unwrap()),
        adoption.final_reference_id
    );
    assert!(
        fixture
            .world
            .get_component::<ScriptReferenceTable>(fixture.entity)
            .unwrap()
            .get(acacia_script_fields::ReferenceId::new(adoption.final_reference_id).unwrap())
            .is_some()
    );

    let retirement_plan = exchange(
        &mut fixture.world,
        transaction_header(
            Opcode::FetchPrepared,
            407,
            retirement_transaction,
            retirement_receipt.fetch_prepared_required_bytes as usize,
        ),
    );
    assert_eq!(retirement_plan.header().status, PacketStatus::Ok);
    let plan = retirement_plan
        .records::<PreparedPlanHeader>(64, 1, "retirement prepared plan")
        .unwrap()[0];
    assert_eq!(plan.retirement_count, 1);
    assert_eq!(plan.retirements_offset, 96);
    let retirement = retirement_plan
        .records::<RetirementIdentity>(plan.retirements_offset, plan.retirement_count, "retirement identities")
        .unwrap()[0];
    assert_eq!(retirement.table_owner_id, adoption.table_owner_id);
    assert_eq!(retirement.reference_id, adoption.final_reference_id);
    assert_eq!(retirement.gc_handle, candidate_handle);
    let retirement_digest = fixture
        .world
        .resource::<PreparedTransactionRegistry>()
        .get(retirement_transaction)
        .unwrap()
        .transaction
        .retirement_digest();
    let retirement_commit = exchange(
        &mut fixture.world,
        commit_packet(
            retirement_receipt.plan_digest,
            Digest128 {
                low: retirement_digest.low(),
                high: retirement_digest.high(),
            },
            retirement_transaction,
            408,
            1,
            &[],
        ),
    );
    assert_eq!(retirement_commit.header().status, PacketStatus::Ok);
    let retirement_commit = retirement_commit
        .records::<CommitReceipt>(64, 1, "retirement commit receipt")
        .unwrap()[0];
    assert_eq!(retirement_commit.owner_revision, 3);
    assert_eq!(retirement_commit.fixed_revision, 3);
    assert_eq!(retirement_commit.adopted_count, 0);
    assert_eq!(retirement_commit.retired_count, 1);
    assert_eq!(fixture.fixed_a(), vec![0; 8]);
    let table = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap();
    assert!(table.is_empty());
    assert_eq!(table.owner().value(), adoption.table_owner_id);
    drop(table);
    assert!(fixture.world.resource::<ScriptStorageEpoch>().get() > reference_epoch);
    assert_eq!(
        drain_mutations(&mut fixture.world).fields,
        vec![ScriptFieldMutation {
            owner: fixture.owner_a,
            field_id: 1,
        }]
    );
}

#[test]
fn prepare_adoption_fields_require_canonical_node_ownership_and_ascending_ids() {
    let mut fixture = Fixture::new(false);
    let reference_layout = fixture
        .world
        .resource::<FieldMapResource>()
        .reference_schema()
        .reference_layout_id(REFERENCE_TYPE)
        .unwrap()
        .value();
    let payload = 42i32.to_le_bytes();

    let canonical_mismatch_layout = exchange(
        &mut fixture.world,
        prepare_adoption_packet_with_fields(
            fixture.owner_a,
            1,
            1,
            1,
            reference_layout ^ 1,
            &[
                TestAdoptionField {
                    local_reference_id: 1,
                    field_id: 3,
                    flags: 0,
                    data: &payload,
                },
                TestAdoptionField {
                    local_reference_id: 1,
                    field_id: 4,
                    flags: 0,
                    data: &payload,
                },
            ],
            409,
        ),
    );
    assert_eq!(
        canonical_mismatch_layout.header().status,
        PacketStatus::IdentityMismatch
    );
    assert_ne!(
        response_detail(&canonical_mismatch_layout),
        "PREPARE adoption fields are not canonical for their node"
    );

    let wrong_local_id = exchange(
        &mut fixture.world,
        prepare_adoption_packet_with_fields(
            fixture.owner_a,
            1,
            1,
            1,
            reference_layout,
            &[
                TestAdoptionField {
                    local_reference_id: 2,
                    field_id: 3,
                    flags: 0,
                    data: &payload,
                },
                TestAdoptionField {
                    local_reference_id: 1,
                    field_id: 4,
                    flags: 0,
                    data: &payload,
                },
            ],
            410,
        ),
    );
    assert_eq!(wrong_local_id.header().status, PacketStatus::InvalidPacket);
    assert_eq!(
        response_detail(&wrong_local_id),
        "PREPARE adoption fields are not canonical for their node"
    );

    let nonzero_flags = exchange(
        &mut fixture.world,
        prepare_adoption_packet_with_fields(
            fixture.owner_a,
            1,
            1,
            1,
            reference_layout,
            &[TestAdoptionField {
                local_reference_id: 1,
                field_id: 3,
                flags: 1,
                data: &payload,
            }],
            411,
        ),
    );
    assert_eq!(nonzero_flags.header().status, PacketStatus::InvalidPacket);
    assert_eq!(
        response_detail(&nonzero_flags),
        "unknown adoption field flags 0x1; known mask is 0x0"
    );

    let equal_field_ids = exchange(
        &mut fixture.world,
        prepare_adoption_packet_with_fields(
            fixture.owner_a,
            1,
            1,
            1,
            reference_layout,
            &[
                TestAdoptionField {
                    local_reference_id: 1,
                    field_id: 3,
                    flags: 0,
                    data: &payload,
                },
                TestAdoptionField {
                    local_reference_id: 1,
                    field_id: 3,
                    flags: 0,
                    data: &payload,
                },
            ],
            412,
        ),
    );
    assert_eq!(equal_field_ids.header().status, PacketStatus::InvalidPacket);
    assert_eq!(
        response_detail(&equal_field_ids),
        "PREPARE adoption fields are not canonical for their node"
    );

    let descending_field_ids = exchange(
        &mut fixture.world,
        prepare_adoption_packet_with_fields(
            fixture.owner_a,
            1,
            1,
            1,
            reference_layout,
            &[
                TestAdoptionField {
                    local_reference_id: 1,
                    field_id: 4,
                    flags: 0,
                    data: &payload,
                },
                TestAdoptionField {
                    local_reference_id: 1,
                    field_id: 3,
                    flags: 0,
                    data: &payload,
                },
            ],
            413,
        ),
    );
    assert_eq!(descending_field_ids.header().status, PacketStatus::InvalidPacket);
    assert_eq!(
        response_detail(&descending_field_ids),
        "PREPARE adoption fields are not canonical for their node"
    );
}
