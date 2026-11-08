use super::support::*;

#[test]
fn mixed_script_rid_and_non_reference_dynamic_prepare_commits_atomically() {
    let mut fixture = Fixture::new(false);
    let reference_owner = fixture.insert_reference();
    let graph_revision = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .graph_revision();
    let detached_reference = (1u64 << 63) | reference_owner.reference_id;
    let label = vec![3, 0, 0, 0, b'n', b'e', b'w'];

    let prepared = exchange(
        &mut fixture.world,
        prepare_patches_packet(
            fixture.owner_a,
            1,
            graph_revision,
            reference_owner.table_owner_id,
            &[
                (1, 1, detached_reference.to_le_bytes().to_vec()),
                (3, 1, label.clone()),
            ],
            310,
            512,
        ),
    );
    assert_eq!(
        prepared.header().status,
        PacketStatus::Ok,
        "{}",
        response_detail(&prepared)
    );
    let transaction_id = prepared.header().transaction_id;
    let receipt = prepared
        .records::<PrepareReceipt>(64, 1, "mixed script prepare receipt")
        .unwrap()[0];
    assert_eq!(fixture.fixed_a(), vec![0; 8]);
    assert_eq!(fixture.label_a(), None);

    let fetched = exchange(
        &mut fixture.world,
        transaction_header(
            Opcode::FetchPrepared,
            311,
            transaction_id,
            receipt.fetch_prepared_required_bytes as usize,
        ),
    );
    assert_eq!(fetched.header().status, PacketStatus::Ok);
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
            312,
            0,
            &[],
        ),
    );
    assert_eq!(committed.header().status, PacketStatus::Ok);
    assert_eq!(
        u64::from_le_bytes(fixture.fixed_a().try_into().unwrap()),
        reference_owner.reference_id
    );
    assert_eq!(fixture.label_a(), Some(label));
    assert_eq!(
        drain_mutations(&mut fixture.world).fields,
        vec![
            ScriptFieldMutation {
                owner: fixture.owner_a,
                field_id: 1,
            },
            ScriptFieldMutation {
                owner: fixture.owner_a,
                field_id: 3,
            },
        ]
    );
}

#[test]
fn mixed_reference_rid_and_non_reference_fixed_prepare_validates_and_commits_atomically() {
    let mut fixture = Fixture::new(false);
    let reference_owner = fixture.insert_reference();
    fixture.set_fixed_a(&reference_owner.reference_id.to_le_bytes());
    let graph_revision = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .graph_revision();
    let detached_self = (1u64 << 63) | reference_owner.reference_id;

    let stale = exchange_with_return(
        &mut fixture.world,
        prepare_patches_packet(
            reference_owner,
            1,
            graph_revision,
            reference_owner.table_owner_id,
            &[
                (1, 2, 42i32.to_le_bytes().to_vec()),
                (2, 1, detached_self.to_le_bytes().to_vec()),
            ],
            320,
            512,
        ),
    );
    assert_eq!(stale.0, u32::from(PacketStatus::RevisionConflict));
    assert_eq!(stale.1.header().status, PacketStatus::RevisionConflict);
    assert_ne!(stale.1.header().flags & PACKET_FLAG_FATAL, 0);

    let malformed = exchange_with_return(
        &mut fixture.world,
        prepare_patches_packet(
            reference_owner,
            1,
            graph_revision,
            reference_owner.table_owner_id,
            &[
                (1, 1, vec![42, 0, 0]),
                (2, 1, detached_self.to_le_bytes().to_vec()),
            ],
            321,
            512,
        ),
    );
    assert_eq!(malformed.0, u32::from(PacketStatus::InvalidPacket));
    assert_eq!(malformed.1.header().status, PacketStatus::InvalidPacket);
    assert_eq!(malformed.1.header().flags & PACKET_FLAG_FATAL, 0);
    assert_eq!(reference_fixed(&fixture, reference_owner), &[0; 16]);

    let prepared = exchange(
        &mut fixture.world,
        prepare_patches_packet(
            reference_owner,
            1,
            graph_revision,
            reference_owner.table_owner_id,
            &[
                (1, 1, 42i32.to_le_bytes().to_vec()),
                (2, 1, detached_self.to_le_bytes().to_vec()),
            ],
            322,
            512,
        ),
    );
    assert_eq!(
        prepared.header().status,
        PacketStatus::Ok,
        "{}",
        response_detail(&prepared)
    );
    let transaction_id = prepared.header().transaction_id;
    let receipt = prepared
        .records::<PrepareReceipt>(64, 1, "mixed reference prepare receipt")
        .unwrap()[0];
    assert_eq!(reference_fixed(&fixture, reference_owner), &[0; 16]);

    let fetched = exchange(
        &mut fixture.world,
        transaction_header(
            Opcode::FetchPrepared,
            323,
            transaction_id,
            receipt.fetch_prepared_required_bytes as usize,
        ),
    );
    assert_eq!(fetched.header().status, PacketStatus::Ok);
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
            324,
            0,
            &[],
        ),
    );
    assert_eq!(committed.header().status, PacketStatus::Ok);
    let fixed = reference_fixed(&fixture, reference_owner);
    assert_eq!(&fixed[..4], &42i32.to_le_bytes());
    assert_eq!(
        u64::from_le_bytes(fixed[8..16].try_into().unwrap()),
        reference_owner.reference_id
    );
    assert_eq!(
        drain_mutations(&mut fixture.world).fields,
        vec![
            ScriptFieldMutation {
                owner: reference_owner,
                field_id: 1,
            },
            ScriptFieldMutation {
                owner: reference_owner,
                field_id: 2,
            },
        ]
    );
}

#[test]
fn reference_owner_non_rid_only_prepare_with_zero_nodes_commits_atomically() {
    let mut fixture = Fixture::new(false);
    let reference_owner = fixture.insert_reference();
    fixture.set_fixed_a(&reference_owner.reference_id.to_le_bytes());
    let graph_revision = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .graph_revision();

    let prepared = exchange(
        &mut fixture.world,
        prepare_patches_packet(
            reference_owner,
            1,
            graph_revision,
            reference_owner.table_owner_id,
            &[(1, 1, 7i32.to_le_bytes().to_vec())],
            325,
            512,
        ),
    );
    assert_eq!(
        prepared.header().status,
        PacketStatus::Ok,
        "{}",
        response_detail(&prepared)
    );
    let transaction_id = prepared.header().transaction_id;
    let receipt = prepared
        .records::<PrepareReceipt>(64, 1, "non-RID reference prepare receipt")
        .unwrap()[0];
    assert_eq!(receipt.adoption_count, 0);
    assert_eq!(receipt.retirement_count, 0);
    assert_eq!(reference_fixed(&fixture, reference_owner), &[0; 16]);

    let fetched = exchange(
        &mut fixture.world,
        transaction_header(
            Opcode::FetchPrepared,
            326,
            transaction_id,
            receipt.fetch_prepared_required_bytes as usize,
        ),
    );
    assert_eq!(fetched.header().status, PacketStatus::Ok);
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
            327,
            0,
            &[],
        ),
    );
    assert_eq!(committed.header().status, PacketStatus::Ok);
    let fixed = reference_fixed(&fixture, reference_owner);
    assert_eq!(&fixed[..4], &7i32.to_le_bytes());
    assert_eq!(&fixed[8..16], &[0; 8]);
    assert_eq!(
        drain_mutations(&mut fixture.world).fields,
        vec![ScriptFieldMutation {
            owner: reference_owner,
            field_id: 1,
        }]
    );
}

#[test]
fn mixed_prepare_rejects_malformed_non_reference_dynamic_payload_without_mutation() {
    let mut fixture = Fixture::new(false);

    let malformed = exchange_with_return(
        &mut fixture.world,
        prepare_patches_packet(
            fixture.owner_a,
            1,
            1,
            0,
            &[
                (1, 1, 0u64.to_le_bytes().to_vec()),
                (3, 1, vec![1, 0, 0, 0]),
            ],
            330,
            512,
        ),
    );
    assert_eq!(malformed.0, u32::from(PacketStatus::InvalidPacket));
    assert_eq!(malformed.1.header().status, PacketStatus::InvalidPacket);
    assert_eq!(malformed.1.header().flags & PACKET_FLAG_FATAL, 0);
    assert_eq!(fixture.fixed_a(), vec![0; 8]);
    assert_eq!(fixture.label_a(), None);
    assert!(
        fixture
            .world
            .get_component::<ScriptReferenceTable>(fixture.entity)
            .is_none()
    );
    assert!(drain_mutations(&mut fixture.world).is_empty());
}

#[test]
fn dynamic_rid_list_prepare_accepts_external_marker_and_rejects_malformed_payload() {
    let mut fixture = Fixture::new_with_dynamic_rid_list();
    let field_id = fixture
        .world
        .resource::<FieldMapResource>()
        .script_packet_field_ids(TYPE_A)
        .unwrap()
        .id_for_name("DynamicTargets")
        .unwrap();
    let reference_owner = fixture.insert_reference();
    let graph_revision = fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .graph_revision();
    let detached_reference = (1u64 << 63) | reference_owner.reference_id;
    let mut malformed_payload = 2i32.to_le_bytes().to_vec();
    malformed_payload.extend_from_slice(&detached_reference.to_le_bytes());

    let malformed = exchange_with_return(
        &mut fixture.world,
        prepare_patches_packet(
            fixture.owner_a,
            1,
            graph_revision,
            reference_owner.table_owner_id,
            &[(field_id, 1, malformed_payload)],
            331,
            512,
        ),
    );
    assert_eq!(malformed.0, u32::from(PacketStatus::InvalidPacket));
    assert_eq!(malformed.1.header().status, PacketStatus::InvalidPacket);
    assert_eq!(malformed.1.header().flags & PACKET_FLAG_FATAL, 0);
    assert_eq!(fixture.dynamic_targets_a(), None);

    let mut replacement = 1i32.to_le_bytes().to_vec();
    replacement.extend_from_slice(&detached_reference.to_le_bytes());
    let prepared = exchange(
        &mut fixture.world,
        prepare_patches_packet(
            fixture.owner_a,
            1,
            graph_revision,
            reference_owner.table_owner_id,
            &[(field_id, 1, replacement)],
            332,
            512,
        ),
    );
    assert_eq!(
        prepared.header().status,
        PacketStatus::Ok,
        "{}",
        response_detail(&prepared)
    );
    let transaction_id = prepared.header().transaction_id;
    let receipt = prepared
        .records::<PrepareReceipt>(64, 1, "dynamic RID list prepare receipt")
        .unwrap()[0];
    assert_eq!(fixture.dynamic_targets_a(), None);

    let fetched = exchange(
        &mut fixture.world,
        transaction_header(
            Opcode::FetchPrepared,
            333,
            transaction_id,
            receipt.fetch_prepared_required_bytes as usize,
        ),
    );
    assert_eq!(fetched.header().status, PacketStatus::Ok);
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
            334,
            0,
            &[],
        ),
    );
    assert_eq!(committed.header().status, PacketStatus::Ok);
    let mut expected = 1i32.to_le_bytes().to_vec();
    expected.extend_from_slice(&reference_owner.reference_id.to_le_bytes());
    assert_eq!(fixture.dynamic_targets_a(), Some(expected));
    assert_eq!(
        drain_mutations(&mut fixture.world).fields,
        vec![ScriptFieldMutation {
            owner: fixture.owner_a,
            field_id,
        }]
    );
}

fn reference_fixed(fixture: &Fixture, owner: OwnerKey) -> Vec<u8> {
    fixture
        .world
        .get_component::<ScriptReferenceTable>(fixture.entity)
        .unwrap()
        .get(ReferenceId::new(owner.reference_id).unwrap())
        .unwrap()
        .fixed()
        .to_vec()
}
