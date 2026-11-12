use super::*;

pub(crate) unsafe extern "C" fn reverse_physics_transaction(
    packet_ptr: *mut u8,
    packet_len: u32,
) -> u32 {
    // SAFETY: this mock is only installed as `ScriptDispatcher::dispatch_packet`, so it is called
    // by the native control crossing with the non-null pointer and exact length of that crossing's
    // packet Vec, held by `&mut` for the call. The nested `managed_exchange` calls build their own
    // buffers, so nothing else reads or writes these bytes while the slice lives; u8 needs no
    // alignment.
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let request = PacketView::decode_request(packet)
        .expect("valid physics reverse packet")
        .header();
    let completed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let view = PacketView::decode_request(packet).unwrap();
        let controls = view
            .records::<DispatchControlRecord>(
                request.records_offset,
                request.record_count,
                "physics transaction controls",
            )
            .unwrap();
        assert_eq!(controls.len(), 1);
        assert!(matches!(
            controls[0].control,
            ScriptDispatchControl::Collision3D | ScriptDispatchControl::Trigger3D
        ));
        let owner = REVERSE_TRANSACTION_OWNER.with(Cell::get).unwrap();
        let request_id = REVERSE_TRANSACTION_REQUEST.fetch_add(4, Ordering::SeqCst);
        let reference_layout = acacia_scripting_core::ffi::access::read_world(|world| {
            world
                .resource::<FieldMapResource>()
                .reference_schema()
                .reference_layout_id(REFERENCE_TYPE)
                .unwrap()
                .get()
        })
        .unwrap();
        let prepare = managed_exchange(prepare_adoption_packet(
            owner,
            1,
            1,
            1,
            reference_layout,
            request_id,
        ));
        assert_eq!(prepare.header().status, PacketStatus::Ok);
        let transaction_id = prepare.header().transaction_id;
        let receipt = prepare
            .records::<PrepareReceipt>(64, 1, "reverse prepare receipt")
            .unwrap()[0];
        let fetched = managed_exchange(transaction_header(
            Opcode::FetchPrepared,
            request_id + 1,
            transaction_id,
            receipt.fetch_prepared_required_bytes as usize,
        ));
        assert_eq!(fetched.header().status, PacketStatus::Ok);
        let plan = fetched
            .records::<PreparedPlanHeader>(64, 1, "reverse prepared plan")
            .unwrap()[0];
        let adoption = fetched
            .records::<AdoptionIdentity>(
                plan.adoptions_offset,
                plan.adoption_count,
                "reverse adoption identity",
            )
            .unwrap()[0];
        let retirement_digest = acacia_scripting_core::ffi::access::read_world(|world| {
            world
                .resource::<PreparedTransactionRegistry>()
                .get(transaction_id)
                .unwrap()
                .transaction
                .retirement_digest()
        })
        .unwrap();
        let committed = managed_exchange(commit_packet(
            receipt.plan_digest,
            Digest128 {
                low: retirement_digest.low(),
                high: retirement_digest.high(),
            },
            transaction_id,
            request_id + 2,
            0,
            &[CommitHandleRecord {
                local_reference_id: adoption.local_reference_id,
                flags: 0,
                gc_handle: 0xabc0 + request_id,
                table_owner_id: adoption.table_owner_id,
                final_reference_id: adoption.final_reference_id,
                concrete_type_id: adoption.concrete_type_id,
                layout_id: adoption.layout_id,
            }],
        ));
        assert_eq!(committed.header().status, PacketStatus::Ok);
    }))
    .is_ok();
    REVERSE_TRANSACTION_OK.store(completed, Ordering::SeqCst);

    packet.fill(0);
    PacketHeader {
        opcode: request.opcode,
        flags: PACKET_FLAG_RESPONSE,
        status: PacketStatus::Ok,
        used_bytes: PACKET_HEADER_BYTES as u32,
        required_bytes: PACKET_HEADER_BYTES as u32,
        record_count: 0,
        records_offset: 0,
        payload_offset: 0,
        payload_length: 0,
        request_id: request.request_id,
        transaction_id: 0,
        storage_epoch: request.storage_epoch,
    }
    .encode(packet)
    .unwrap();
    u32::from(PacketStatus::Ok)
}

pub(crate) unsafe extern "C" fn capture_retirement_dispatch(
    packet_ptr: *mut u8,
    packet_len: u32,
) -> u32 {
    // SAFETY: the handle and fixture tests install this mock only as
    // `ScriptDispatcher::dispatch_packet`, and the native retirement crossing calls it with the
    // non-null pointer and exact length of its own mutably borrowed packet Vec, so the slice covers
    // initialized, writable bytes exclusive to this callback; u8 needs no alignment.
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let request = {
        let view = PacketView::decode_request(packet).expect("valid retirement dispatch request");
        let header = view.header();
        let controls = view
            .records::<DispatchControlRecord>(
                header.records_offset,
                header.record_count,
                "retirement controls",
            )
            .expect("retirement controls");
        assert_eq!(controls.len(), 1);
        assert_eq!(controls[0].control, ScriptDispatchControl::RetireReferences);
        let retirements = view
            .records::<RetirementIdentity>(
                controls[0].entries_offset,
                controls[0].entry_count,
                "retirement identities",
            )
            .expect("retirement identities");
        assert_eq!(retirements.len(), 1);
        RETIREMENT_DISPATCH_EPOCH.with(|epoch| epoch.set(header.storage_epoch));
        header
    };
    packet.fill(0);
    PacketHeader {
        opcode: request.opcode,
        flags: PACKET_FLAG_RESPONSE,
        status: PacketStatus::Ok,
        used_bytes: PACKET_HEADER_BYTES as u32,
        required_bytes: PACKET_HEADER_BYTES as u32,
        record_count: 0,
        records_offset: 0,
        payload_offset: 0,
        payload_length: 0,
        request_id: request.request_id,
        transaction_id: 0,
        storage_epoch: request.storage_epoch,
    }
    .encode(packet)
    .unwrap();
    u32::from(PacketStatus::Ok)
}
