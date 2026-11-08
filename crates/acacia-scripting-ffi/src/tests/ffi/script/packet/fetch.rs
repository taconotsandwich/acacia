use super::support::*;

#[test]
fn commit_preserves_sibling_dynamic_writes_after_prepare() {
    let mut fixture = Fixture::new(true);
    let encode_string = |value: &str| {
        let mut encoded = (value.len() as i32).to_le_bytes().to_vec();
        encoded.extend_from_slice(value.as_bytes());
        encoded
    };
    fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .dynamic_fields_mut(fixture.entity)
        .unwrap()
        .set(
            TYPE_B,
            "Label".to_owned(),
            DynamicFieldValue::binary(encode_string("before")),
        );
    let reference_layout = fixture
        .world
        .resource::<FieldMapResource>()
        .reference_schema()
        .reference_layout_id(REFERENCE_TYPE)
        .unwrap()
        .get();

    let prepared = exchange(
        &mut fixture.world,
        prepare_fixed_and_dynamic_adoption_packet(fixture.owner_a, reference_layout, 473),
    );
    assert_eq!(prepared.header().status, PacketStatus::Ok);
    let transaction_id = prepared.header().transaction_id;
    let receipt = prepared
        .records::<PrepareReceipt>(64, 1, "sibling prepare receipt")
        .unwrap()[0];
    let fetched = exchange(
        &mut fixture.world,
        transaction_header(
            Opcode::FetchPrepared,
            474,
            transaction_id,
            receipt.fetch_prepared_required_bytes as usize,
        ),
    );
    assert_eq!(fetched.header().status, PacketStatus::Ok);
    let plan = fetched
        .records::<PreparedPlanHeader>(64, 1, "sibling prepared plan")
        .unwrap()[0];
    let adoption = fetched
        .records::<AdoptionIdentity>(
            plan.adoptions_offset,
            plan.adoption_count,
            "sibling adoption",
        )
        .unwrap()[0];

    let sibling_write = encode_string("after");
    fixture
        .world
        .resource_mut::<ManagedScriptStore>()
        .dynamic_fields_mut(fixture.entity)
        .unwrap()
        .set(
            TYPE_B,
            "Label".to_owned(),
            DynamicFieldValue::binary(sibling_write.clone()),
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
            475,
            0,
            &[CommitHandleRecord {
                local_reference_id: adoption.local_reference_id,
                flags: 0,
                gc_handle: 0xcaff,
                table_owner_id: adoption.table_owner_id,
                final_reference_id: adoption.final_reference_id,
                concrete_type_id: adoption.concrete_type_id,
                layout_id: adoption.layout_id,
            }],
        ),
    );
    assert_eq!(committed.header().status, PacketStatus::Ok);
    assert_eq!(
        fixture
            .world
            .resource::<ManagedScriptStore>()
            .dynamic_fields(fixture.entity)
            .unwrap()
            .get(TYPE_B, "Label")
            .unwrap()
            .bytes,
        sibling_write
    );
}

#[test]
fn fetch_script_and_reference_responses_have_exact_canonical_tails() {
    let mut fixture = Fixture::new(false);
    let reference_owner = fixture.insert_reference();

    let flags =
        FETCH_FLAG_FIXED_BLOB | FETCH_FLAG_ALL_DYNAMIC_FIELDS | FETCH_FLAG_RESOLVE_REFERENCES;
    let too_small = exchange(
        &mut fixture.world,
        fetch_packet(fixture.owner_a, 0, flags, &[], 499, 128),
    );
    assert_eq!(too_small.header().status, PacketStatus::BufferTooSmall);
    assert_eq!(too_small.header().used_bytes, 64);
    assert_eq!(too_small.header().required_bytes, 412);
    let script = exchange(
        &mut fixture.world,
        fetch_packet(fixture.owner_a, 0, flags, &[], 500, 1024),
    );
    assert_eq!(script.header().status, PacketStatus::Ok);
    assert_eq!(script.header().used_bytes, 412);
    let snapshot = script
        .records::<OwnerSnapshot>(64, 1, "script owner snapshot")
        .unwrap()[0];
    assert_eq!(snapshot.dynamic_records_offset, 168);
    assert_eq!(snapshot.dynamic_record_count, 3);
    assert_eq!(snapshot.resolved_references_offset, 240);
    assert_eq!(snapshot.resolved_reference_count, 2);
    assert_eq!((snapshot.fixed_offset, snapshot.fixed_length), (368, 8));
    assert_eq!(
        (
            snapshot.canonical_name_offset,
            snapshot.canonical_name_length
        ),
        (400, 12)
    );
    let dynamic = script
        .records::<DynamicFieldRecord>(
            snapshot.dynamic_records_offset,
            snapshot.dynamic_record_count,
            "script dynamic metadata",
        )
        .unwrap();
    assert_eq!(dynamic[0].field_id, 2);
    assert_eq!(dynamic[0].flags, DYNAMIC_FIELD_FLAG_CONTAINS_REFERENCES);
    assert_eq!((dynamic[0].data_offset, dynamic[0].data_length), (376, 8));
    assert_eq!(dynamic[1].field_id, 3);
    assert_eq!(dynamic[1].flags, DYNAMIC_FIELD_FLAG_IS_NULL);
    assert_eq!((dynamic[1].data_offset, dynamic[1].data_length), (384, 4));
    assert_eq!(dynamic[2].field_id, 4);
    assert_eq!(dynamic[2].flags, 0);
    assert_eq!((dynamic[2].data_offset, dynamic[2].data_length), (392, 4));
    let resolved = script
        .records::<ResolvedReferenceRecord>(
            snapshot.resolved_references_offset,
            snapshot.resolved_reference_count,
            "script resolved references",
        )
        .unwrap();
    assert_eq!(resolved[0].field_id, 1);
    assert_eq!(resolved[0].role, ReferenceRole::Fixed);
    assert_eq!(resolved[1].field_id, 2);
    assert_eq!(resolved[1].role, ReferenceRole::DynamicValue);
    assert!(
        resolved
            .iter()
            .all(|record| record.flags == RESOLVED_REFERENCE_FLAG_NULL)
    );
    assert_eq!(&script.bytes()[368..376], &[0; 8]);
    assert_eq!(&script.bytes()[376..384], &[0; 8]);
    assert_eq!(&script.bytes()[384..388], &(-1i32).to_le_bytes());
    assert_eq!(&script.bytes()[392..396], &0i32.to_le_bytes());
    assert_eq!(&script.bytes()[400..412], b"Packet.TestA");

    let metadata = exchange(
        &mut fixture.world,
        fetch_packet(
            fixture.owner_a,
            0,
            flags | FETCH_FLAG_METADATA_ONLY,
            &[],
            501,
            1024,
        ),
    );
    assert_eq!(metadata.header().used_bytes, 380);
    let metadata_snapshot = metadata
        .records::<OwnerSnapshot>(64, 1, "metadata-only owner snapshot")
        .unwrap()[0];
    assert_eq!(
        (
            metadata_snapshot.fixed_offset,
            metadata_snapshot.fixed_length
        ),
        (0, 0)
    );
    let metadata_dynamic = metadata
        .records::<DynamicFieldRecord>(
            metadata_snapshot.dynamic_records_offset,
            metadata_snapshot.dynamic_record_count,
            "metadata-only dynamic field",
        )
        .unwrap();
    assert!(
        metadata_dynamic
            .iter()
            .all(|field| (field.data_offset, field.data_length) == (0, 0))
    );
    assert_eq!(&metadata.bytes()[368..380], b"Packet.TestA");

    let unchanged = exchange(
        &mut fixture.world,
        fetch_packet(
            fixture.owner_a,
            snapshot.owner_revision,
            FETCH_FLAG_FIXED_BLOB,
            &[],
            502,
            128,
        ),
    );
    assert_eq!(unchanged.header().used_bytes, 64);
    assert_ne!(unchanged.header().flags & PACKET_FLAG_UNCHANGED, 0);

    let reference = exchange(
        &mut fixture.world,
        fetch_packet(
            reference_owner,
            0,
            FETCH_FLAG_FIXED_BLOB | FETCH_FLAG_RESOLVE_REFERENCES,
            &[],
            503,
            512,
        ),
    );
    assert_eq!(reference.header().status, PacketStatus::Ok);
    assert_eq!(reference.header().used_bytes, 264);
    let reference_snapshot = reference
        .records::<OwnerSnapshot>(64, 1, "reference owner snapshot")
        .unwrap()[0];
    assert_eq!(reference_snapshot.dynamic_record_count, 0);
    assert_eq!(
        (
            reference_snapshot.resolved_references_offset,
            reference_snapshot.resolved_reference_count
        ),
        (168, 1)
    );
    assert_eq!(
        (
            reference_snapshot.fixed_offset,
            reference_snapshot.fixed_length
        ),
        (232, 16)
    );
    assert_eq!(
        (
            reference_snapshot.canonical_name_offset,
            reference_snapshot.canonical_name_length
        ),
        (248, 16)
    );
    assert_eq!(&reference.bytes()[232..248], &[0; 16]);
    assert_eq!(&reference.bytes()[248..264], b"Packet.Reference");
}
