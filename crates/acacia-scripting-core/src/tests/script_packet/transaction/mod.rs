use acacia_core::engine::EntityBits;
use std::collections::BTreeMap;

use super::digests::{
    CanonicalDigestBytes, digest_retirements, encode_plan_bytes, encode_retirement_ack_bytes, hash128, map_adoptions,
    terminal_digest, validate_commit_handles,
};
use super::error::PreparedTransactionError;
use super::*;

fn adoption(local_id: u32, reference_id: u64) -> PreparedAdoption {
    PreparedAdoption {
        local_id,
        table_owner_id: 7,
        reference_id,
        concrete_type_id: 11 + u64::from(local_id),
        layout_id: 21 + u64::from(local_id),
    }
}

fn handle(adoption: PreparedAdoption, gc_handle: u64) -> PreparedCommitHandle {
    PreparedCommitHandle::new(
        adoption.local_id,
        gc_handle,
        adoption.table_owner_id,
        adoption.reference_id,
        adoption.concrete_type_id,
        adoption.layout_id,
    )
}

fn retirement(reason: RetirementReason) -> PreparedRetirement {
    PreparedRetirement {
        table_owner_id: 7,
        reference_id: 9,
        concrete_type_id: 11,
        layout_id: 13,
        gc_handle: 15,
        reason,
    }
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

#[test]
fn canonical_transaction_bytes_and_xxh3_digests_are_frozen() {
    let table_owner = ReferenceOwnerId::new(0x0102_0304_0506_0708).unwrap();
    let payload = ReferencePayload::new(
        vec![0xaa, 0xbb, 0xcc],
        BTreeMap::from([("alpha".to_owned(), vec![0x01, 0x02]), ("z".to_owned(), vec![0xff])]),
    );
    let adoptions = [
        PreparedAdoption {
            local_id: 1,
            table_owner_id: table_owner.value(),
            reference_id: 0x1112_1314_1516_1718,
            concrete_type_id: 0x2122_2324_2526_2728,
            layout_id: 0x3132_3334_3536_3738,
        },
        PreparedAdoption {
            local_id: 2,
            table_owner_id: table_owner.value(),
            reference_id: 0x4142_4344_4546_4748,
            concrete_type_id: 0x5152_5354_5556_5758,
            layout_id: 0x6162_6364_6566_6768,
        },
    ];
    let retirements = [PreparedRetirement {
        table_owner_id: table_owner.value(),
        reference_id: 0x7172_7374_7576_7778,
        concrete_type_id: 0x8182_8384_8586_8788,
        layout_id: 0x9192_9394_9596_9798,
        gc_handle: 0xa1a2_a3a4_a5a6_a7a8,
        reason: RetirementReason::Reload,
    }];

    let plan_bytes = encode_plan_bytes(table_owner, &adoptions, &retirements, &payload).unwrap();
    assert_eq!(
        hex(&plan_bytes),
        "6163616369612d7363726970742d706c616e00080706050403020103000000aabbcc0200000005000000616c706861020000000102010000007a01000000ff02000000010000000807060504030201181716151413121128272625242322213837363534333231020000000807060504030201484746454443424158575655545352516867666564636261010000000807060504030201787776757473727188878685848382819897969594939291a8a7a6a5a4a3a2a103000000"
    );
    let plan_digest = hash128(&plan_bytes);
    assert_eq!(
        plan_digest,
        PlanDigest::new(0xd4bf_6910_768c_daf4, 0x9ebe_d42f_83d3_46fb)
    );

    let retirement_bytes = encode_retirement_ack_bytes(plan_digest, &retirements).unwrap();
    assert_eq!(
        hex(&retirement_bytes),
        "6163616369612d7363726970742d7265746972656d656e742d61636b00f4da8c761069bfd4fb46d3832fd4be9e010000000807060504030201787776757473727188878685848382819897969594939291a8a7a6a5a4a3a2a103000000"
    );
    assert_eq!(
        hash128(&retirement_bytes),
        PlanDigest::new(0x208c_bd25_fbc6_88af, 0x4025_a5a6_664d_0c82)
    );
    assert_eq!(
        terminal_digest(
            plan_digest,
            0x0101_0101_0101_0101,
            0x0202_0202_0202_0202,
            0x0303_0303_0303_0303,
            table_owner.value(),
            2,
            1,
        ),
        0xd62c_7e6d_a7ed_9715
    );
}

#[test]
fn retirement_digest_is_framed_stable_and_binds_every_field() {
    let first = retirement(RetirementReason::Sweep);
    let plan = PlanDigest::new(1, 2);
    let digest = digest_retirements(plan, &[first]).unwrap();
    assert!(!digest.is_zero());
    assert_eq!(digest, digest_retirements(plan, &[first]).unwrap());

    let mut changed = first;
    changed.reason = RetirementReason::Reload;
    assert_ne!(digest, digest_retirements(plan, &[changed]).unwrap());
    changed = first;
    changed.concrete_type_id += 1;
    assert_ne!(digest, digest_retirements(plan, &[changed]).unwrap());
    changed = first;
    changed.layout_id += 1;
    assert_ne!(digest, digest_retirements(plan, &[changed]).unwrap());
    assert_ne!(digest, digest_retirements(plan, &[]).unwrap());
}

#[test]
fn payload_digest_framing_rejects_variable_boundary_ambiguity() {
    let mut first_dynamic = BTreeMap::new();
    first_dynamic.insert("a".to_owned(), b"bc".to_vec());
    let first = ReferencePayload::new(Vec::new(), first_dynamic);
    let mut second_dynamic = BTreeMap::new();
    second_dynamic.insert("ab".to_owned(), b"c".to_vec());
    let second = ReferencePayload::new(Vec::new(), second_dynamic);

    let mut first_digest = CanonicalDigestBytes::new(b"payload-test");
    first_digest.write_payload(&first).unwrap();
    let mut second_digest = CanonicalDigestBytes::new(b"payload-test");
    second_digest.write_payload(&second).unwrap();
    assert_ne!(first_digest.finish(), second_digest.finish());
}

#[test]
fn full_commit_handle_identity_and_global_aliases_are_rejected() {
    let first = adoption(1, 9);
    let second = adoption(2, 10);
    let adoptions = [first, second];
    let forbidden = BTreeSet::from([70]);
    let valid = [handle(first, 71), handle(second, 72)];
    validate_commit_handles(&adoptions, &forbidden, &valid).unwrap();

    let mut wrong_identity = valid;
    wrong_identity[0].layout_id += 1;
    assert!(matches!(
        validate_commit_handles(&adoptions, &forbidden, &wrong_identity),
        Err(PreparedTransactionError::AdoptionIdentityMismatch { local_id: 1 })
    ));

    let aliased_existing = [handle(first, 70), handle(second, 72)];
    assert!(matches!(
        validate_commit_handles(&adoptions, &forbidden, &aliased_existing),
        Err(PreparedTransactionError::InvalidAdoptionHandle {
            local_id: 1,
            handle: 70
        })
    ));

    let duplicate = [handle(first, 71), handle(second, 71)];
    assert!(matches!(
        validate_commit_handles(&adoptions, &forbidden, &duplicate),
        Err(PreparedTransactionError::InvalidAdoptionHandle {
            local_id: 2,
            handle: 71
        })
    ));
}

#[test]
fn commit_validation_is_stateful_and_digest_exact() {
    let table = ScriptReferenceTable::new(acacia_script_fields::field_map::FieldMapResource::new().reference_schema());
    let owner = table.owner();
    let retirements = Vec::new();
    let retirement_digest = digest_retirements(PlanDigest::new(1, 2), &retirements).unwrap();
    let mut transaction = PreparedReferenceTransaction {
        base_owner: owner,
        base_revision: 0,
        staged_table: table,
        source: ReferenceMutationSource::script(5),
        source_payload: ReferencePayload::default(),
        adoptions: Vec::new(),
        retirements,
        state: PreparedTransactionState::Prepared,
        sweep_staged: true,
        digest: PlanDigest::new(1, 2),
        retirement_digest,
    };

    assert!(matches!(
        transaction.validate_commit(PlanDigest::new(1, 2), retirement_digest, 0, &[]),
        Err(PreparedTransactionError::PlanNotFetched)
    ));
    transaction.mark_fetched().unwrap();
    assert!(matches!(
        transaction.validate_commit(PlanDigest::new(2, 1), retirement_digest, 0, &[]),
        Err(PreparedTransactionError::PlanDigestMismatch)
    ));
    transaction
        .validate_commit(PlanDigest::new(1, 2), retirement_digest, 0, &[])
        .unwrap();
    assert_eq!(transaction.state(), PreparedTransactionState::Ready);
    assert!(matches!(
        transaction.validate_commit(PlanDigest::new(1, 2), retirement_digest, 0, &[]),
        Err(PreparedTransactionError::PlanNotFetched)
    ));
}

#[test]
fn validated_commit_leaves_the_retryable_transaction_fetched() {
    let table = ScriptReferenceTable::new(acacia_script_fields::field_map::FieldMapResource::new().reference_schema());
    let owner = table.owner();
    let retirements = Vec::new();
    let digest = PlanDigest::new(1, 2);
    let retirement_digest = digest_retirements(digest, &retirements).unwrap();
    let mut transaction = PreparedReferenceTransaction {
        base_owner: owner,
        base_revision: 0,
        staged_table: table,
        source: ReferenceMutationSource::script(5),
        source_payload: ReferencePayload::default(),
        adoptions: Vec::new(),
        retirements,
        state: PreparedTransactionState::Prepared,
        sweep_staged: true,
        digest,
        retirement_digest,
    };
    transaction.mark_fetched().unwrap();

    let validated = transaction.validated_commit(digest, retirement_digest, 0, &[]).unwrap();

    assert_eq!(transaction.state(), PreparedTransactionState::Fetched);
    assert_eq!(validated.state(), PreparedTransactionState::Ready);
    assert!(transaction.validated_commit(digest, retirement_digest, 0, &[]).is_ok());
}

#[test]
fn terminal_receipt_digest_is_nonzero_and_revision_sensitive() {
    let plan = PlanDigest::new(1, 2);
    let first = terminal_digest(plan, 3, 4, 5, 6, 7, 8);
    assert_ne!(first, 0);
    assert_ne!(first, terminal_digest(plan, 4, 4, 5, 6, 7, 8));
}

fn adoption_fixture_schema() -> (Arc<ReferenceSchema>, u64, u64) {
    use acacia_script_fields::field_map::{
        DYNAMIC_TAG_I32, FIELD_TAG_REFERENCE_RID, FieldBlobEntry, FieldEntry, FieldMapMetadata, FieldMapResource,
        ReferenceBinding, ReferenceContract, ReferenceContractId, ReferenceFieldRole, ReferenceImplementer,
        ReferenceTypeEntry, reflection::seal_field_map_metadata_layout_fingerprints,
    };

    const SCRIPT_TYPE: u64 = 0x51;
    const NODE_TYPE: u64 = 0xa1;
    let metadata = seal_field_map_metadata_layout_fingerprints(FieldMapMetadata {
        script_types: vec![FieldBlobEntry {
            network_schema_id: 0,
            type_id: SCRIPT_TYPE,
            layout_fingerprint: 0,
            blob_size: 8,
            blob_alignment: 8,
            fields: vec![FieldEntry {
                former_names: Vec::new(),
                replication: Default::default(),
                type_tag: FIELD_TAG_REFERENCE_RID,
                ecs_offset: 0,
                name: "Root".to_owned(),
            }],
            dynamic_fields: Vec::new(),
            default_blob: vec![0; 8],
            dynamic_defaults: Vec::new(),
        }],
        reference_types: vec![ReferenceTypeEntry {
            full_name: "Packet.TestNode".to_owned(),
            factory_eligible: true,
            field_blob: FieldBlobEntry {
                network_schema_id: 0,
                type_id: NODE_TYPE,
                layout_fingerprint: 0,
                blob_size: 16,
                blob_alignment: 8,
                fields: vec![
                    FieldEntry {
                        former_names: Vec::new(),
                        replication: Default::default(),
                        type_tag: DYNAMIC_TAG_I32,
                        ecs_offset: 0,
                        name: "Value".to_owned(),
                    },
                    FieldEntry {
                        former_names: Vec::new(),
                        replication: Default::default(),
                        type_tag: FIELD_TAG_REFERENCE_RID,
                        ecs_offset: 8,
                        name: "Next".to_owned(),
                    },
                ],
                dynamic_fields: Vec::new(),
                default_blob: vec![0; 16],
                dynamic_defaults: Vec::new(),
            },
        }],
        reference_contracts: vec![ReferenceContract {
            declared_type: "Packet.ITestNode".to_owned(),
            implementers: vec![ReferenceImplementer {
                full_name: "Packet.TestNode".to_owned(),
                type_id: NODE_TYPE,
            }],
        }],
        reference_bindings: vec![
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Script,
                owner_type_id: SCRIPT_TYPE,
                field_name: "Root".to_owned(),
                role: ReferenceFieldRole::Fixed,
                contract_id: ReferenceContractId(0),
            },
            ReferenceBinding {
                owner_kind: SerializedTypeOwnerKind::Reference,
                owner_type_id: NODE_TYPE,
                field_name: "Next".to_owned(),
                role: ReferenceFieldRole::Fixed,
                contract_id: ReferenceContractId(0),
            },
        ],
    })
    .unwrap();
    (
        FieldMapResource::from_metadata(metadata).reference_schema(),
        SCRIPT_TYPE,
        NODE_TYPE,
    )
}

#[test]
fn prepare_new_script_table_maps_adopted_nodes_into_transaction_plan() {
    let (schema, script_type, node_type) = adoption_fixture_schema();
    let layout_id = schema.reference_layout_id(node_type).unwrap().value();

    let mut first_blob = vec![0; 16];
    first_blob[..4].copy_from_slice(&10i32.to_le_bytes());
    first_blob[8..16].copy_from_slice(&2u64.to_le_bytes());
    let mut second_blob = vec![0; 16];
    second_blob[..4].copy_from_slice(&20i32.to_le_bytes());

    let nodes = [
        DetachedReferenceNode::new(node_type, ReferencePayload::new(first_blob, BTreeMap::new())),
        DetachedReferenceNode::new(node_type, ReferencePayload::new(second_blob, BTreeMap::new())),
    ];
    let patches = [ReferenceMutationPatch::new(
        "Root".to_owned(),
        0u64.to_le_bytes().to_vec(),
        1u64.to_le_bytes().to_vec(),
    )];
    let entity = Entity::new(1, 1);
    let transaction = PreparedReferenceTransaction::prepare_new_script_table(
        schema,
        entity,
        ReferenceMutationSource::script(script_type),
        &ReferencePayload::new(vec![0; 8], BTreeMap::new()),
        &patches,
        &nodes,
    )
    .unwrap();

    assert_eq!(
        transaction.adoptions(),
        [
            PreparedAdoption {
                local_id: 1,
                table_owner_id: transaction.base_owner().value(),
                reference_id: 1,
                concrete_type_id: node_type,
                layout_id,
            },
            PreparedAdoption {
                local_id: 2,
                table_owner_id: transaction.base_owner().value(),
                reference_id: 2,
                concrete_type_id: node_type,
                layout_id,
            },
        ]
    );
}

#[test]
fn map_adoptions_sorts_valid_entries_and_rejects_zero_overflow_and_duplicates() {
    use acacia_script_fields::reference_table::mutation::AdoptedReference;

    let (schema, _, node_type) = adoption_fixture_schema();
    let layout_id = schema.reference_layout_id(node_type).unwrap();
    let owner = ReferenceOwnerId::new(77).unwrap();
    let ref_one = ReferenceId::new(11).unwrap();
    let ref_two = ReferenceId::new(22).unwrap();

    let mapped = map_adoptions(
        owner,
        &[
            AdoptedReference::new(3, ref_two, node_type, layout_id),
            AdoptedReference::new(1, ref_one, node_type, layout_id),
        ],
    )
    .unwrap();
    assert_eq!(
        mapped,
        vec![
            PreparedAdoption {
                local_id: 1,
                table_owner_id: owner.value(),
                reference_id: ref_one.value(),
                concrete_type_id: node_type,
                layout_id: layout_id.value(),
            },
            PreparedAdoption {
                local_id: 3,
                table_owner_id: owner.value(),
                reference_id: ref_two.value(),
                concrete_type_id: node_type,
                layout_id: layout_id.value(),
            },
        ]
    );

    assert!(matches!(
        map_adoptions(owner, &[AdoptedReference::new(0, ref_one, node_type, layout_id)]),
        Err(PreparedTransactionError::LocalIdOutOfRange(0))
    ));
    let overflow = u64::from(u32::MAX) + 1;
    assert!(matches!(
        map_adoptions(
            owner,
            &[AdoptedReference::new(overflow, ref_one, node_type, layout_id)]
        ),
        Err(PreparedTransactionError::LocalIdOutOfRange(id)) if id == overflow
    ));
    assert!(matches!(
        map_adoptions(
            owner,
            &[
                AdoptedReference::new(4, ref_one, node_type, layout_id),
                AdoptedReference::new(4, ref_two, node_type, layout_id),
            ]
        ),
        Err(PreparedTransactionError::DuplicateLocalId)
    ));
}
