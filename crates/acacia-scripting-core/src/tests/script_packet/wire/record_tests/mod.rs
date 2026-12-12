use super::test_support::*;
use super::*;

#[test]
fn header_has_the_frozen_little_endian_golden_vector() {
    let header = PacketHeader {
        opcode: Opcode::Commit,
        flags: PACKET_FLAG_RESPONSE | PACKET_FLAG_RESET_CACHES,
        status: PacketStatus::Ok,
        used_bytes: 128,
        required_bytes: 128,
        record_count: 1,
        records_offset: 64,
        payload_offset: 112,
        payload_length: 16,
        request_id: 0x0102_0304_0506_0708,
        transaction_id: 0x1112_1314_1516_1718,
        storage_epoch: 0x2122_2324_2526_2728,
    };
    let version = PACKET_ABI_VERSION.to_le_bytes();
    let expected = [
        0x41, 0x43, 0x53, 0x50, version[0], version[1], 0x40, 0x00, 0x12, 0x00, 0x03, 0x00, 0x00, 0x00, 0x00, 0x00,
        0x80, 0x00, 0x00, 0x00, 0x80, 0x00, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x40, 0x00, 0x00, 0x00, 0x70, 0x00,
        0x00, 0x00, 0x10, 0x00, 0x00, 0x00, 0x08, 0x07, 0x06, 0x05, 0x04, 0x03, 0x02, 0x01, 0x18, 0x17, 0x16, 0x15,
        0x14, 0x13, 0x12, 0x11, 0x28, 0x27, 0x26, 0x25, 0x24, 0x23, 0x22, 0x21,
    ];
    let mut packet = [0; 128];
    header.encode(&mut packet).unwrap();
    assert_eq!(&packet[..PACKET_HEADER_BYTES], &expected);
    assert_eq!(PacketHeader::decode(&packet).unwrap(), header);
}

#[test]
fn owner_key_has_the_frozen_little_endian_golden_vector() {
    let owner = reference_owner();
    let expected = [
        0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x08, 0x07, 0x06, 0x05, 0x04, 0x03, 0x02, 0x01, 0x18, 0x17,
        0x16, 0x15, 0x14, 0x13, 0x12, 0x11, 0x28, 0x27, 0x26, 0x25, 0x24, 0x23, 0x22, 0x21, 0x38, 0x37, 0x36, 0x35,
        0x34, 0x33, 0x32, 0x31, 0x48, 0x47, 0x46, 0x45, 0x44, 0x43, 0x42, 0x41,
    ];
    let mut bytes = [0; OwnerKey::SIZE];
    owner.encode(&mut bytes).unwrap();
    assert_eq!(bytes, expected);
    assert_eq!(OwnerKey::decode(&expected).unwrap(), owner);
}

#[test]
fn script_owner_requires_a_nonzero_attachment_identity() {
    assert!(matches!(
        OwnerKey::script(1, 2, 3, 0),
        Err(WireError::InvalidOwnerKey("script owner attachment identity is zero"))
    ));

    let mut bytes = [0; OwnerKey::SIZE];
    write_u32(&mut bytes, 0, OwnerKind::Script.into()).unwrap();
    write_u64(&mut bytes, 8, 1).unwrap();
    write_u64(&mut bytes, 16, 2).unwrap();
    write_u64(&mut bytes, 24, 3).unwrap();
    assert!(matches!(
        OwnerKey::decode(&bytes),
        Err(WireError::InvalidOwnerKey("script owner attachment identity is zero"))
    ));
}

#[test]
fn adoption_node_has_the_frozen_packed_golden_vector() {
    let node = AdoptionNode {
        local_reference_id: 0x0102_0304,
        dynamic_start: 0x1122_3344,
        concrete_type_id: 0x1112_1314_1516_1718,
        expected_layout_id: 0x2122_2324_2526_2728,
        fixed_offset: 0x0102_0308,
        fixed_length: 0x0000_0100,
        dynamic_count: 0x1234,
    };
    let expected = [
        0x04, 0x03, 0x02, 0x01, 0x44, 0x33, 0x22, 0x11, 0x18, 0x17, 0x16, 0x15, 0x14, 0x13, 0x12, 0x11, 0x28, 0x27,
        0x26, 0x25, 0x24, 0x23, 0x22, 0x21, 0x08, 0x03, 0x02, 0x01, 0x00, 0x01, 0x00, 0x00, 0x34, 0x12, 0x00, 0x00,
        0x00, 0x00, 0x00, 0x00,
    ];
    let mut bytes = [0; AdoptionNode::SIZE];
    node.encode(&mut bytes).unwrap();
    assert_eq!(bytes, expected);
    assert_eq!(AdoptionNode::decode(&bytes).unwrap(), node);
}

#[test]
fn every_frozen_record_round_trips_at_its_exact_size() {
    let script = script_owner();
    let reference = reference_owner();

    round_trip(script);
    round_trip(FetchQuery {
        owner: script,
        known_owner_revision: 0,
        field_ids_offset: 128,
        field_count: 3,
        flags: FETCH_FLAG_FIXED_BLOB | FETCH_FLAG_RESOLVE_REFERENCES,
    });
    round_trip(OwnerSnapshot {
        owner: script,
        owner_revision: 3,
        fixed_revision: 4,
        graph_revision: 5,
        fixed_offset: 128,
        fixed_length: 16,
        dynamic_records_offset: 144,
        dynamic_record_count: 2,
        resolved_references_offset: 192,
        resolved_reference_count: 1,
        canonical_name_offset: 256,
        canonical_name_length: 4,
    });
    round_trip(DynamicFieldRecord {
        field_id: 7,
        encoding: DynamicEncoding::List,
        flags: DYNAMIC_FIELD_FLAG_CONTAINS_REFERENCES,
        field_revision: 8,
        data_offset: 320,
        data_length: 9,
    });
    round_trip(ResolvedReferenceRecord {
        occurrence_id: 9,
        field_id: 7,
        wire_offset: 12,
        role: ReferenceRole::DynamicValue,
        flags: RESOLVED_REFERENCE_FLAG_HANDLE_PRESENT | RESOLVED_REFERENCE_FLAG_NAME_PRESENT,
        reference_id: 10,
        table_owner_id: 11,
        concrete_type_id: 12,
        layout_id: 13,
        gc_handle: 14,
        canonical_name_offset: 400,
        canonical_name_length: 4,
    });
    round_trip(PatchOwnerRecord {
        owner: script,
        expected_owner_revision: 15,
        patches_offset: 128,
        patch_count: 2,
    });
    round_trip(NonReferencePatch {
        field_id: 3,
        flags: 0,
        expected_field_revision: 16,
        value_offset: 256,
        value_length: 8,
    });
    round_trip(PatchResult {
        field_id: 3,
        field_revision: 17,
    });
    round_trip(OwnerRevisionRecord {
        owner: script,
        owner_revision: 18,
        fixed_revision: 19,
        graph_revision: 20,
        patch_results_offset: 144,
        patch_result_count: 2,
    });
    round_trip(InstallHandleRecord {
        owner: reference,
        expected_graph_revision: 21,
        candidate_gc_handle: 22,
    });
    round_trip(InstallHandleResult {
        winner_gc_handle: 22,
        graph_revision: 23,
        flags: INSTALL_HANDLE_RESULT_FLAG_INSTALLED_CANDIDATE,
    });
    round_trip(PrepareSourceRecord {
        owner: script,
        expected_owner_revision: 24,
        expected_graph_revision: 25,
        external_table_owner_id: 26,
        patches_offset: 160,
        patch_count: 2,
        nodes_offset: 224,
        node_count: 1,
        node_fields_offset: 264,
        node_field_count: 2,
    });
    round_trip(MutationPatch {
        field_id: 4,
        flags: PATCH_FLAG_DETACHED_REFERENCE_IDS,
        expected_field_revision: 27,
        replacement_offset: 320,
        replacement_length: 8,
    });
    round_trip(AdoptionNode {
        local_reference_id: 1,
        dynamic_start: 0,
        concrete_type_id: 28,
        expected_layout_id: 29,
        fixed_offset: 400,
        fixed_length: 16,
        dynamic_count: 2,
    });
    round_trip(AdoptionField {
        local_reference_id: 1,
        field_id: 5,
        data_offset: 416,
        data_length: 7,
        flags: 0,
    });
    round_trip(PrepareReceipt {
        plan_digest: digest(30),
        fetch_prepared_required_bytes: 1024,
        adoption_count: 1,
        retirement_count: 2,
        flags: PREPARE_RECEIPT_FLAG_CREATED_TABLE | PREPARE_RECEIPT_FLAG_HAS_RETIREMENTS,
        expiry_dispatch_serial: 32,
        predicted_owner_revision: 33,
    });
    round_trip(PreparedPlanHeader {
        plan_digest: digest(34),
        adoption_count: 1,
        retirement_count: 2,
        adoptions_offset: 96,
        retirements_offset: 136,
    });
    round_trip(AdoptionIdentity {
        local_reference_id: 1,
        table_owner_id: 35,
        final_reference_id: 36,
        concrete_type_id: 37,
        layout_id: 38,
    });
    round_trip(RetirementIdentity {
        table_owner_id: 35,
        reference_id: 39,
        concrete_type_id: 40,
        layout_id: 41,
        gc_handle: 42,
        reason: 1,
    });
    round_trip(CommitBody {
        plan_digest: digest(43),
        retirement_ack_digest: digest(45),
        handles_offset: 112,
        handle_count: 1,
        validated_retirement_count: 2,
        flags: 0,
    });
    round_trip(CommitHandleRecord {
        local_reference_id: 1,
        flags: 0,
        gc_handle: 47,
        table_owner_id: 35,
        final_reference_id: 36,
        concrete_type_id: 37,
        layout_id: 38,
    });
    round_trip(CommitReceipt {
        owner_revision: 48,
        fixed_revision: 49,
        graph_revision: 50,
        table_owner_id: 35,
        adopted_count: 1,
        retired_count: 2,
        terminal_digest: 51,
    });
    round_trip(DispatchPhaseRecord {
        phase: ScriptDispatchPhase::FixedUpdate,
        flags: 0,
        entries_offset: 96,
        entry_count: 1,
        dispatch_serial: 51,
        delta_seconds: 0.25,
    });
    round_trip(DispatchPhaseEntry {
        gc_handle: 52,
        entity_bits: 53,
        script_type_id: 54,
        flags: PHASE_ENTRY_FLAG_START | PHASE_ENTRY_FLAG_INVOKE,
        fixed_blob: DispatchFixedBlob {
            page: 2,
            word_offset: 3,
            len: 56,
            generation: 57,
        },
    });
    round_trip(DispatchControlRecord {
        control: ScriptDispatchControl::Awake,
        flags: 0,
        entries_offset: 96,
        entry_count: 1,
        dispatch_serial: 55,
        context_entity_bits: 0,
    });
    round_trip(DispatchLifecycleEntry {
        gc_handle: 56,
        entity_bits: 57,
        script_type_id: 58,
    });
    round_trip(DispatchAttachmentEntry {
        gc_handle: 56,
        entity_bits: 57,
        script_type_id: 58,
        attachment_identity: 59,
        enabled: 1,
        fixed_blob: DispatchFixedBlob {
            page: 2,
            word_offset: 3,
            len: 60,
            generation: 61,
        },
    });

    assert_eq!(FetchQuery::SIZE, 64);
    assert_eq!(OwnerSnapshot::SIZE, 104);
    assert_eq!(DynamicFieldRecord::SIZE, 24);
    assert_eq!(ResolvedReferenceRecord::SIZE, 64);
    assert_eq!(PatchOwnerRecord::SIZE, 64);
    assert_eq!(NonReferencePatch::SIZE, 32);
    assert_eq!(OwnerRevisionRecord::SIZE, 80);
    assert_eq!(PatchResult::SIZE, 16);
    assert_eq!(InstallHandleRecord::SIZE, 64);
    assert_eq!(InstallHandleResult::SIZE, 24);
    assert_eq!(PrepareSourceRecord::SIZE, 96);
    assert_eq!(MutationPatch::SIZE, 32);
    assert_eq!(AdoptionNode::SIZE, 40);
    assert_eq!(AdoptionField::SIZE, 24);
    assert_eq!(PrepareReceipt::SIZE, 48);
    assert_eq!(PreparedPlanHeader::SIZE, 32);
    assert_eq!(AdoptionIdentity::SIZE, 40);
    assert_eq!(RetirementIdentity::SIZE, 48);
    assert_eq!(CommitBody::SIZE, 48);
    assert_eq!(CommitHandleRecord::SIZE, 48);
    assert_eq!(CommitReceipt::SIZE, 48);
    assert_eq!(DispatchPhaseRecord::SIZE, 32);
    assert_eq!(DispatchPhaseEntry::SIZE, 40);
    assert_eq!(DispatchControlRecord::SIZE, 32);
    assert_eq!(DispatchLifecycleEntry::SIZE, 24);
    assert_eq!(DispatchAttachmentEntry::SIZE, 48);
}
