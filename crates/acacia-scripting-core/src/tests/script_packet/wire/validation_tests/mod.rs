use super::test_support::*;
use super::*;
use crate::script_packet::limits::{
    FIXED_ARENA_MAX_PAGES, FIXED_ARENA_PAGE_BYTES, FIXED_ARENA_WORD_BYTES, MAX_FIXED_BLOB_BYTES,
};

#[test]
fn attachment_entry_rejects_noncanonical_enabled_reserved_padding_and_blob_bounds() {
    let entry = DispatchAttachmentEntry {
        gc_handle: 1,
        entity_bits: 2,
        script_type_id: 3,
        attachment_identity: 4,
        enabled: 1,
        fixed_blob: DispatchFixedBlob {
            page: 1,
            word_offset: 2,
            len: 8,
            generation: 5,
        },
    };
    let mut bytes = [0; DispatchAttachmentEntry::SIZE];
    entry.encode(&mut bytes).unwrap();
    assert_eq!(DispatchAttachmentEntry::decode(&bytes).unwrap(), entry);

    bytes[32] = 2;
    assert_eq!(
        DispatchAttachmentEntry::decode(&bytes),
        Err(WireError::InvalidSemantics("DispatchAttachmentEntry.enabled"))
    );

    bytes[32] = 1;
    bytes[35] = 1;
    assert_eq!(
        DispatchAttachmentEntry::decode(&bytes),
        Err(WireError::NonZeroReserved {
            field: "DispatchAttachmentEntry.reserved"
        })
    );

    bytes[35] = 0;
    bytes[44..48].fill(0);
    assert_eq!(
        DispatchAttachmentEntry::decode(&bytes),
        Err(WireError::InvalidSemantics(
            "dispatch attachment entry carries a fixed blob without a generation"
        ))
    );
}

#[test]
fn all_status_opcode_encoding_and_flag_values_are_frozen() {
    for (raw, status) in [
        PacketStatus::Ok,
        PacketStatus::InvalidPacket,
        PacketStatus::AbiMismatch,
        PacketStatus::BufferTooSmall,
        PacketStatus::LimitExceeded,
        PacketStatus::NotFound,
        PacketStatus::IdentityMismatch,
        PacketStatus::RevisionConflict,
        PacketStatus::TransactionNotFound,
        PacketStatus::TransactionState,
        PacketStatus::HandleRejected,
        PacketStatus::AccessViolation,
        PacketStatus::Internal,
        PacketStatus::FatalManaged,
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(u32::from(status), raw as u32);
        assert_eq!(PacketStatus::try_from(raw as u32).unwrap(), status);
    }
    assert_eq!(u16::from(Opcode::Fetch), 0x0001);
    assert_eq!(u16::from(Opcode::PatchNonReference), 0x0002);
    assert_eq!(u16::from(Opcode::InstallHandles), 0x0003);
    assert_eq!(u16::from(Opcode::Prepare), 0x0010);
    assert_eq!(u16::from(Opcode::FetchPrepared), 0x0011);
    assert_eq!(u16::from(Opcode::Commit), 0x0012);
    assert_eq!(u16::from(Opcode::Abort), 0x0013);
    assert_eq!(u16::from(Opcode::DispatchPhase), 0x8001);
    assert_eq!(u16::from(Opcode::DispatchControl), 0x8002);
    assert_eq!(u16::from(ScriptDispatchControl::BeginFrame), 0);
    assert_eq!(u16::from(ScriptDispatchControl::EndFrame), 1);
    assert_eq!(u16::from(ScriptDispatchControl::Awake), 2);
    assert_eq!(u16::from(ScriptDispatchControl::Enable), 3);
    assert_eq!(u16::from(ScriptDispatchControl::Disable), 4);
    assert_eq!(u16::from(ScriptDispatchControl::Destroy), 5);
    assert_eq!(u16::from(ScriptDispatchControl::RetireReferences), 6);
    assert_eq!(u16::from(ScriptDispatchControl::PumpEvents), 7);
    assert_eq!(u16::from(ScriptDispatchControl::EntityDestroyed), 12);
    assert_eq!(u16::from(ScriptDispatchControl::BindAttachment), 13);
    assert_eq!(u16::from(ScriptDispatchControl::InvokeMethod), 17);
    assert_eq!(u16::from(ScriptDispatchControl::InputFixedStep), 18);
    assert_eq!(u16::from(ScriptDispatchControl::ReleaseGCHandles), 21);
    assert_eq!(u16::from(ScriptDispatchControl::ApplicationSuspended), 22);
    assert_eq!(u16::from(ScriptDispatchControl::ApplicationResumed), 23);
    assert_eq!(u16::from(ScriptDispatchControl::LowMemory), 24);
    assert_eq!(u16::from(ScriptDispatchControl::FixedUpdateWaits), 25);
    assert_eq!(u16::from(ScriptDispatchControl::EndOfFrameWaits), 26);
    assert_eq!(PACKET_KNOWN_FLAGS, 0x000f);
}

#[test]
fn builder_produces_canonical_ranges_and_clears_stale_bytes() {
    let dynamic = DynamicFieldRecord {
        field_id: 1,
        encoding: DynamicEncoding::Scalar,
        flags: 0,
        field_revision: 1,
        data_offset: 88,
        data_length: 3,
    };
    let mut packet = [0xaa; 128];
    let mut builder = PacketBuilder::new(&mut packet, Opcode::Fetch, 7).unwrap();
    let records = builder.append_records(&[dynamic], "dynamic records").unwrap();
    let payload = builder.append_bytes(b"abc", "payload").unwrap();
    builder.set_top_level_records(records, 1).unwrap();
    builder.set_byte_payload(payload);
    let used = builder.finish().unwrap();
    assert_eq!(used, 91);
    assert!(packet[used..].iter().all(|byte| *byte == 0));

    let view = PacketView::decode_request_with_records::<DynamicFieldRecord>(&packet).unwrap();
    assert_eq!(
        view.records::<DynamicFieldRecord>(64, 1, "dynamic records").unwrap(),
        vec![dynamic]
    );
    assert_eq!(view.byte_range(88, 3, "payload").unwrap(), b"abc");
}

#[test]
fn canonical_validation_rejects_overlap_gaps_padding_and_trailing_bytes() {
    fn view_with_used(used: u32) -> Vec<u8> {
        let mut packet = vec![0; used as usize];
        let mut header = PacketHeader::request(Opcode::Fetch, 1);
        header.used_bytes = used;
        header.required_bytes = used;
        header.encode(&mut packet).unwrap();
        packet
    }

    let packet = view_with_used(80);
    let view = PacketView::decode(&packet).unwrap();
    let overlap = [
        WireRange::bytes(64, 16, "first").unwrap(),
        WireRange::bytes(72, 8, "second").unwrap(),
    ];
    assert!(matches!(
        view.validate_canonical_ranges(&overlap),
        Err(WireError::OverlappingRange { .. })
    ));

    let gap = [WireRange::bytes(72, 8, "gap").unwrap()];
    assert_eq!(
        view.validate_canonical_ranges(&gap),
        Err(WireError::NonCanonicalOffset {
            expected: 64,
            actual: 72,
        })
    );

    let mut packet = view_with_used(73);
    packet[65] = 1;
    let view = PacketView::decode(&packet).unwrap();
    let padded = [
        WireRange::bytes(64, 1, "first").unwrap(),
        WireRange::bytes(72, 1, "second").unwrap(),
    ];
    assert_eq!(
        view.validate_canonical_ranges(&padded),
        Err(WireError::NonZeroPadding { offset: 65 })
    );

    let packet = view_with_used(72);
    let view = PacketView::decode(&packet).unwrap();
    assert_eq!(
        view.validate_canonical_ranges(&[WireRange::bytes(64, 1, "only").unwrap()]),
        Err(WireError::TrailingBytes {
            expected_end: 65,
            used: 72,
        })
    );
}

#[test]
fn malformed_headers_offsets_reserved_fields_and_utf8_are_rejected() {
    let mut valid = [0; PACKET_HEADER_BYTES];
    PacketHeader::request(Opcode::Fetch, 1).encode(&mut valid).unwrap();
    for length in 0..PACKET_HEADER_BYTES {
        assert!(matches!(
            PacketHeader::decode(&valid[..length]),
            Err(WireError::Truncated { .. })
        ));
    }

    let mut malformed = valid;
    malformed[0] ^= 1;
    assert!(matches!(
        PacketHeader::decode(&malformed),
        Err(WireError::InvalidMagic(_))
    ));

    let mut malformed = valid;
    write_u16(&mut malformed, 10, 0x8000).unwrap();
    assert!(matches!(
        PacketHeader::decode(&malformed),
        Err(WireError::UnknownFlags { .. })
    ));

    assert!(matches!(
        WireRange::bytes(65, 1, "unaligned"),
        Err(WireError::MisalignedOffset { .. })
    ));
    assert!(matches!(
        WireRange::bytes(64, 0, "bad pair"),
        Err(WireError::InvalidOffsetPair { .. })
    ));

    let mut owner = [0; OwnerKey::SIZE];
    reference_owner().encode(&mut owner).unwrap();
    owner[4] = 1;
    assert_eq!(
        OwnerKey::decode(&owner),
        Err(WireError::NonZeroReserved {
            field: "OwnerKey.reserved"
        })
    );

    let mut packet = vec![0; 72];
    let mut header = PacketHeader::request(Opcode::Fetch, 1);
    header.used_bytes = 72;
    header.required_bytes = 72;
    header.payload_offset = 64;
    header.payload_length = 1;
    header.encode(&mut packet).unwrap();
    packet[64] = 0xff;
    let view = PacketView::decode(&packet).unwrap();
    assert_eq!(view.utf8(64, 1, "text"), Err(WireError::InvalidUtf8));
}

#[test]
fn strict_direction_validation_rejects_invalid_response_combinations() {
    let mut packet = [0; PACKET_HEADER_BYTES];
    let mut unchanged = PacketHeader::request(Opcode::Fetch, 1);
    unchanged.flags = PACKET_FLAG_RESPONSE | PACKET_FLAG_UNCHANGED;
    unchanged.required_bytes = PACKET_HEADER_BYTES as u32;
    unchanged.encode(&mut packet).unwrap();
    PacketView::decode_response(&packet).unwrap();

    let mut invalid = unchanged;
    invalid.opcode = Opcode::Commit;
    invalid.encode(&mut packet).unwrap();
    assert!(matches!(
        PacketView::decode_response(&packet),
        Err(WireError::InvalidSemantics(_))
    ));

    let mut too_small = PacketHeader::request(Opcode::Fetch, 2);
    too_small.flags = PACKET_FLAG_RESPONSE;
    too_small.status = PacketStatus::BufferTooSmall;
    too_small.required_bytes = 128;
    too_small.encode(&mut packet).unwrap();
    PacketView::decode_response(&packet).unwrap();

    too_small.required_bytes = 64;
    too_small.encode(&mut packet).unwrap();
    assert!(matches!(
        PacketView::decode_response(&packet),
        Err(WireError::InvalidSemantics(_))
    ));

    let mut fatal_packet = [0; 72];
    let fatal = PacketHeader {
        opcode: Opcode::DispatchPhase,
        flags: PACKET_FLAG_RESPONSE | PACKET_FLAG_FATAL,
        status: PacketStatus::FatalManaged,
        used_bytes: 68,
        required_bytes: 68,
        record_count: 0,
        records_offset: 0,
        payload_offset: 64,
        payload_length: 4,
        request_id: 3,
        transaction_id: 0,
        storage_epoch: 1,
    };
    fatal.encode(&mut fatal_packet).unwrap();
    fatal_packet[64..68].copy_from_slice(b"boom");
    PacketView::decode_response(&fatal_packet).unwrap();

    let mut conflict_packet = [0; 72];
    let conflict = PacketHeader {
        opcode: Opcode::Commit,
        flags: PACKET_FLAG_RESPONSE | PACKET_FLAG_FATAL,
        status: PacketStatus::RevisionConflict,
        used_bytes: 69,
        required_bytes: 69,
        record_count: 0,
        records_offset: 0,
        payload_offset: 64,
        payload_length: 5,
        request_id: 4,
        transaction_id: 1,
        storage_epoch: 1,
    };
    conflict.encode(&mut conflict_packet).unwrap();
    conflict_packet[64..69].copy_from_slice(b"stale");
    PacketView::decode_response(&conflict_packet).unwrap();

    let mut missing_fatal = conflict;
    missing_fatal.flags = PACKET_FLAG_RESPONSE;
    missing_fatal.encode(&mut conflict_packet).unwrap();
    assert!(matches!(
        PacketView::decode_response(&conflict_packet),
        Err(WireError::InvalidSemantics(_))
    ));
}

#[test]
fn error_responses_require_a_canonical_nonempty_detail_body() {
    fn error_response(used: u32, payload_offset: u32, payload_length: u32) -> Vec<u8> {
        let mut packet = vec![0; used as usize];
        let header = PacketHeader {
            opcode: Opcode::Fetch,
            flags: PACKET_FLAG_RESPONSE,
            status: PacketStatus::LimitExceeded,
            used_bytes: used,
            required_bytes: used,
            record_count: 0,
            records_offset: 0,
            payload_offset,
            payload_length,
            request_id: 1,
            transaction_id: 0,
            storage_epoch: 0,
        };
        header.encode(&mut packet).unwrap();
        if payload_length != 0 {
            let start = payload_offset as usize;
            let end = start + payload_length as usize;
            packet[start..end].fill(b'x');
        }
        packet
    }

    PacketView::decode_response(&error_response(68, 64, 4)).unwrap();

    for packet in [
        error_response(64, 0, 0),
        error_response(72, 0, 0),
        error_response(76, 72, 4),
        error_response(72, 64, 4),
    ] {
        assert!(matches!(
            PacketView::decode_response(&packet),
            Err(WireError::InvalidSemantics(_))
        ));
    }
}

#[test]
fn request_epoch_required_bytes_and_transaction_semantics_are_strict() {
    let mut packet = [0; PACKET_HEADER_BYTES];
    let request = PacketHeader::request(Opcode::Fetch, 1);
    request.encode(&mut packet).unwrap();
    PacketView::decode_request(&packet).unwrap();

    let mut invalid = request;
    invalid.required_bytes = PACKET_HEADER_BYTES as u32;
    invalid.encode(&mut packet).unwrap();
    assert!(PacketView::decode_request(&packet).is_err());

    invalid = request;
    invalid.storage_epoch = 1;
    invalid.encode(&mut packet).unwrap();
    assert!(PacketView::decode_request(&packet).is_err());

    let mut reverse = PacketHeader::request(Opcode::DispatchPhase, 2);
    reverse.storage_epoch = 1;
    reverse.encode(&mut packet).unwrap();
    PacketView::decode_request(&packet).unwrap();
    reverse.storage_epoch = 0;
    reverse.encode(&mut packet).unwrap();
    assert!(PacketView::decode_request(&packet).is_err());

    invalid = PacketHeader::request(Opcode::Commit, 3);
    invalid.encode(&mut packet).unwrap();
    assert!(PacketView::decode_request(&packet).is_err());
    invalid.transaction_id = 7;
    invalid.encode(&mut packet).unwrap();
    PacketView::decode_request(&packet).unwrap();

    invalid = PacketHeader::request(Opcode::Prepare, 4);
    invalid.transaction_id = 7;
    invalid.encode(&mut packet).unwrap();
    assert!(PacketView::decode_request(&packet).is_err());
}

#[test]
fn dispatch_phase_entry_blob_validates_generation_and_arena_bounds() {
    let entry = DispatchPhaseEntry {
        gc_handle: 1,
        entity_bits: 2,
        script_type_id: 3,
        flags: PHASE_ENTRY_FLAG_INVOKE,
        fixed_blob: DispatchFixedBlob {
            page: 1,
            word_offset: 2,
            len: 8,
            generation: 4,
        },
    };
    let mut bytes = [0; DispatchPhaseEntry::SIZE];
    entry.encode(&mut bytes).unwrap();
    assert_eq!(DispatchPhaseEntry::decode(&bytes).unwrap(), entry);

    let without_generation = DispatchPhaseEntry {
        fixed_blob: DispatchFixedBlob {
            generation: 0,
            ..entry.fixed_blob
        },
        ..entry
    };
    assert!(without_generation.encode(&mut bytes).is_err());

    let out_of_range_page = DispatchPhaseEntry {
        fixed_blob: DispatchFixedBlob {
            page: FIXED_ARENA_MAX_PAGES as u16,
            ..entry.fixed_blob
        },
        ..entry
    };
    assert!(out_of_range_page.encode(&mut bytes).is_err());

    let overflow_slot = DispatchPhaseEntry {
        fixed_blob: DispatchFixedBlob {
            word_offset: (FIXED_ARENA_PAGE_BYTES / FIXED_ARENA_WORD_BYTES) as u16,
            ..entry.fixed_blob
        },
        ..entry
    };
    assert!(overflow_slot.encode(&mut bytes).is_err());

    entry.encode(&mut bytes).unwrap();
    bytes[36..40].fill(0);
    assert!(DispatchPhaseEntry::decode(&bytes).is_err());
}

#[test]
fn dispatch_fixed_blob_length_limit_is_inclusive() {
    let largest = DispatchPhaseEntry {
        gc_handle: 1,
        entity_bits: 2,
        script_type_id: 3,
        flags: PHASE_ENTRY_FLAG_INVOKE,
        fixed_blob: DispatchFixedBlob {
            page: 0,
            word_offset: 0,
            len: MAX_FIXED_BLOB_BYTES as u32,
            generation: 1,
        },
    };
    let mut bytes = [0; DispatchPhaseEntry::SIZE];
    largest.encode(&mut bytes).unwrap();
    assert_eq!(DispatchPhaseEntry::decode(&bytes).unwrap(), largest);

    let oversized = DispatchPhaseEntry {
        fixed_blob: DispatchFixedBlob {
            len: MAX_FIXED_BLOB_BYTES as u32 + 1,
            ..largest.fixed_blob
        },
        ..largest
    };
    assert_eq!(
        oversized.encode(&mut bytes),
        Err(WireError::InvalidSemantics(
            "dispatch phase entry fixed blob exceeds arena bounds"
        ))
    );
}

#[test]
fn dispatch_phase_and_control_semantics_are_strict() {
    let entry = DispatchPhaseEntry {
        gc_handle: 1,
        entity_bits: 2,
        script_type_id: 3,
        flags: PHASE_ENTRY_FLAG_START,
        fixed_blob: Default::default(),
    };
    let update = DispatchPhaseRecord {
        phase: ScriptDispatchPhase::Update,
        flags: 0,
        entries_offset: 96,
        entry_count: 1,
        dispatch_serial: 1,
        delta_seconds: 0.0,
    };
    update.validate_entries(&[entry]).unwrap();

    let fixed = DispatchPhaseRecord {
        phase: ScriptDispatchPhase::FixedUpdate,
        ..update
    };
    assert!(fixed.validate_entries(&[entry]).is_err());

    let mut bytes = [0; DispatchPhaseRecord::SIZE];
    let invalid_delta = DispatchPhaseRecord {
        delta_seconds: f32::NAN,
        ..update
    };
    assert!(invalid_delta.encode(&mut bytes).is_err());

    let begin = DispatchControlRecord {
        control: ScriptDispatchControl::BeginFrame,
        flags: 0,
        entries_offset: 0,
        entry_count: 0,
        dispatch_serial: 2,
        context_entity_bits: 0,
    };
    begin.encode(&mut bytes).unwrap();

    let entity_destroyed = DispatchControlRecord {
        control: ScriptDispatchControl::EntityDestroyed,
        dispatch_serial: 3,
        context_entity_bits: 4,
        ..begin
    };
    entity_destroyed.encode(&mut bytes).unwrap();
    assert!(
        DispatchControlRecord {
            context_entity_bits: 0,
            ..entity_destroyed
        }
        .encode(&mut bytes)
        .is_err()
    );

    let retire = DispatchControlRecord {
        control: ScriptDispatchControl::RetireReferences,
        flags: 0,
        entries_offset: 96,
        entry_count: 1,
        dispatch_serial: 4,
        context_entity_bits: 4,
    };
    retire.encode(&mut bytes).unwrap();
    assert!(
        DispatchControlRecord {
            context_entity_bits: 0,
            ..retire
        }
        .encode(&mut bytes)
        .is_err()
    );
    assert!(
        DispatchControlRecord {
            entries_offset: 96,
            entry_count: 1,
            ..begin
        }
        .encode(&mut bytes)
        .is_err()
    );

    let release = DispatchControlRecord {
        control: ScriptDispatchControl::ReleaseGCHandles,
        flags: 0,
        entries_offset: 96,
        entry_count: 2,
        dispatch_serial: 5,
        context_entity_bits: 0,
    };
    release.encode(&mut bytes).unwrap();
    assert!(
        DispatchControlRecord {
            entries_offset: 0,
            entry_count: 0,
            ..release
        }
        .encode(&mut bytes)
        .is_err()
    );
    assert!(
        DispatchControlRecord {
            context_entity_bits: 4,
            ..release
        }
        .encode(&mut bytes)
        .is_err()
    );
}

#[test]
fn null_and_non_null_reference_contracts_are_strict() {
    let null = ResolvedReferenceRecord {
        occurrence_id: 1,
        field_id: 2,
        wire_offset: 0,
        role: ReferenceRole::Fixed,
        flags: RESOLVED_REFERENCE_FLAG_NULL,
        reference_id: 0,
        table_owner_id: 0,
        concrete_type_id: 0,
        layout_id: 0,
        gc_handle: 0,
        canonical_name_offset: 0,
        canonical_name_length: 0,
    };
    let mut null_bytes = [0; ResolvedReferenceRecord::SIZE];
    null.encode(&mut null_bytes).unwrap();
    assert_eq!(ResolvedReferenceRecord::decode(&null_bytes).unwrap(), null);

    let mut invalid = null;
    invalid.gc_handle = 1;
    let mut bytes = [0; ResolvedReferenceRecord::SIZE];
    assert!(invalid.encode(&mut bytes).is_err());

    let mut non_null = null;
    non_null.flags = RESOLVED_REFERENCE_FLAG_HANDLE_PRESENT;
    non_null.reference_id = 3;
    non_null.table_owner_id = 4;
    non_null.concrete_type_id = 5;
    non_null.layout_id = 6;
    non_null.gc_handle = 7;
    let mut non_null_bytes = [0; ResolvedReferenceRecord::SIZE];
    non_null.encode(&mut non_null_bytes).unwrap();
    assert_eq!(ResolvedReferenceRecord::decode(&non_null_bytes).unwrap(), non_null);

    non_null.flags = 0;
    assert!(non_null.encode(&mut bytes).is_err());
}

#[test]
fn little_endian_primitive_round_trips_cover_many_values_and_offsets() {
    let mut state = 0x4d59_5df4_d0f3_3173_u64;
    let mut bytes = [0; 24];
    for index in 0..10_000 {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let offset = index % 9;
        write_u64(&mut bytes, offset, state).unwrap();
        assert_eq!(read_u64(&bytes, offset).unwrap(), state);
        assert_eq!(&bytes[offset..offset + 8], &state.to_le_bytes(), "iteration {index}");
    }
}

#[test]
fn copied_packet_does_not_borrow_from_or_depend_on_the_source_heap() {
    let owner = reference_owner();
    let mut source = vec![0; OwnerKey::SIZE];
    owner.encode(&mut source).unwrap();
    let copied = source.clone();
    source.fill(0xdd);
    assert_eq!(OwnerKey::decode(&copied).unwrap(), owner);
}
