use crate::script_packet::{
    DispatchAttachmentEntry, DispatchControlRecord, DispatchLifecycleEntry, Opcode, PACKET_HEADER_BYTES, PacketBuilder,
    PacketView, RetirementIdentity, WireRange, WireRecord,
};

use super::{DispatchControlBatch, ManagedDispatchState, align8};

pub(super) fn encode_request(
    state: &mut ManagedDispatchState,
    controls: &[DispatchControlBatch],
    records: &[DispatchControlRecord],
    request_id: u64,
    storage_epoch: u64,
    used_bytes: usize,
) -> crate::script_packet::PacketHeader {
    let mut builder = PacketBuilder::new(&mut state.packet, Opcode::DispatchControl, request_id)
        .expect("failed to allocate dispatch control packet");
    let top = builder
        .append_records(records, "dispatch controls")
        .expect("failed to encode dispatch controls");
    builder
        .set_top_level_records(
            top,
            u32::try_from(records.len()).expect("control record count exceeds u32"),
        )
        .expect("failed to set dispatch control records");
    for (control, record) in controls.iter().zip(records) {
        encode_control_payload(&mut builder, control, record);
    }
    let tail_start = align8(PACKET_HEADER_BYTES + records.len() * DispatchControlRecord::SIZE);
    if used_bytes > tail_start {
        builder.set_byte_payload(
            WireRange::bytes(
                u32::try_from(tail_start).expect("control tail offset exceeds u32"),
                u32::try_from(used_bytes - tail_start).expect("control tail bytes exceed u32"),
                "dispatch control tail",
            )
            .expect("invalid dispatch control tail"),
        );
    }
    builder.header_mut().storage_epoch = storage_epoch;
    let used = builder.finish().expect("failed to finish dispatch control packet");
    assert_eq!(used, used_bytes);
    PacketView::decode_request(&state.packet)
        .expect("native dispatch control request is invalid")
        .header()
}

fn encode_control_payload(
    builder: &mut PacketBuilder<'_>,
    control: &DispatchControlBatch,
    record: &DispatchControlRecord,
) {
    match control {
        DispatchControlBatch::DispatchUIEvent { payload } => {
            let size = u32::try_from(payload.len()).expect("UI dispatch payload exceeds u32");
            let mut bytes = vec![0; 8 + align8(payload.len())];
            bytes[..4].copy_from_slice(&size.to_le_bytes());
            bytes[8..8 + payload.len()].copy_from_slice(payload);
            let range = builder
                .append_bytes(&bytes, "UI dispatch event")
                .expect("UI dispatch encoding");
            assert_eq!(range.offset(), record.entries_offset);
        }
        DispatchControlBatch::ReleaseGCHandles { handles } => {
            let bytes: Vec<u8> = handles.iter().flat_map(|handle| handle.to_le_bytes()).collect();
            let range = builder
                .append_bytes(&bytes, "GC handle releases")
                .expect("GC handle release encoding");
            assert_eq!(range.offset(), record.entries_offset);
            assert_eq!(range.length() as usize, bytes.len());
        }
        DispatchControlBatch::Method { target, payload } => {
            use crate::script_packet::DispatchMethodEntry;
            let offset = align8(record.entries_offset as usize + DispatchMethodEntry::SIZE);
            let entry = DispatchMethodEntry {
                gc_handle: target.gc_handle,
                entity_bits: target.entity_bits,
                script_type_id: target.script_type_id,
                attachment_identity: target.attachment_identity,
                method_id: target.method_id,
                arguments_offset: if payload.is_empty() {
                    0
                } else {
                    u32::try_from(offset).expect("method offset exceeds u32")
                },
                arguments_length: u32::try_from(payload.len()).expect("method payload exceeds u32"),
            };
            let encoded = builder
                .append_records(&[entry], "dispatch method")
                .expect("failed to encode dispatch method");
            assert_record_range(encoded, record, DispatchMethodEntry::SIZE);
            let mut padded = payload.clone();
            padded.resize(align8(padded.len()), 0);
            let arguments = builder
                .append_bytes(&padded, "dispatch method arguments")
                .expect("failed to encode dispatch method arguments");
            assert_eq!(arguments.offset(), entry.arguments_offset);
        }
        DispatchControlBatch::Empty(_) | DispatchControlBatch::EntityDestroyed { .. } => {}
        DispatchControlBatch::Lifecycle { entries, .. } => {
            let encoded = builder
                .append_records(entries, "dispatch lifecycle entries")
                .expect("failed to encode lifecycle entries");
            assert_record_range(encoded, record, DispatchLifecycleEntry::SIZE);
        }
        DispatchControlBatch::Attachments { entries } => {
            let encoded = builder
                .append_records(entries, "dispatch attachment entries")
                .expect("failed to encode attachment entries");
            assert_record_range(encoded, record, DispatchAttachmentEntry::SIZE);
        }
        DispatchControlBatch::RetireReferences { entries, .. } => {
            let encoded = builder
                .append_records(entries, "dispatch retirement entries")
                .expect("failed to encode retirement entries");
            assert_record_range(encoded, record, RetirementIdentity::SIZE);
        }
    }
}

fn assert_record_range(range: WireRange, record: &DispatchControlRecord, record_size: usize) {
    assert_eq!(range.offset(), record.entries_offset);
    assert_eq!(range.length() as usize, record.entry_count as usize * record_size);
}
