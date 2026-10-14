use crate::script_packet::{
    DispatchAttachmentEntry, DispatchCollisionEntry, DispatchContactPoint2D,
    DispatchContactPoint3D, DispatchControlRecord, DispatchLifecycleEntry, DispatchTriggerEntry,
    Opcode, PacketBuilder, PacketView, RetirementIdentity, WireRange, WireRecord,
    PACKET_HEADER_BYTES,
};

use super::{align8, DispatchCollisionBatchEntry, DispatchControlBatch, ManagedDispatchState};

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
    let used = builder
        .finish()
        .expect("failed to finish dispatch control packet");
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
        DispatchControlBatch::Collision3D { entries, contacts } => {
            encode_collision_payload(
                builder,
                record,
                entries,
                contacts,
                DispatchContactPoint3D::SIZE,
                "3D",
            );
        }
        DispatchControlBatch::Trigger3D { entries } => {
            let encoded = builder
                .append_records(entries, "dispatch 3D trigger entries")
                .expect("failed to encode 3D trigger entries");
            assert_record_range(encoded, record, DispatchTriggerEntry::SIZE);
        }
        DispatchControlBatch::Collision2D { entries, contacts } => {
            encode_collision_payload(
                builder,
                record,
                entries,
                contacts,
                DispatchContactPoint2D::SIZE,
                "2D",
            );
        }
        DispatchControlBatch::Trigger2D { entries } => {
            let encoded = builder
                .append_records(entries, "dispatch 2D trigger entries")
                .expect("failed to encode 2D trigger entries");
            assert_record_range(encoded, record, DispatchTriggerEntry::SIZE);
        }
    }
}

fn encode_collision_payload<T: WireRecord>(
    builder: &mut PacketBuilder<'_>,
    record: &DispatchControlRecord,
    entries: &[DispatchCollisionBatchEntry],
    contacts: &[T],
    contact_size: usize,
    dimension: &str,
) {
    let contacts_offset =
        align8(record.entries_offset as usize + entries.len() * DispatchCollisionEntry::SIZE);
    let wire_entries = collision_wire_entries(entries, contacts_offset, contact_size);
    let encoded = builder
        .append_records(&wire_entries, "dispatch collision entries")
        .unwrap_or_else(|_| panic!("failed to encode {dimension} collision entries"));
    assert_record_range(encoded, record, DispatchCollisionEntry::SIZE);
    if !contacts.is_empty() {
        let encoded_contacts = builder
            .append_records(contacts, "dispatch contacts")
            .unwrap_or_else(|_| panic!("failed to encode {dimension} contacts"));
        assert_eq!(encoded_contacts.offset() as usize, contacts_offset);
    }
}

fn collision_wire_entries(
    entries: &[DispatchCollisionBatchEntry],
    contacts_offset: usize,
    contact_size: usize,
) -> Vec<DispatchCollisionEntry> {
    let mut cursor = contacts_offset;
    entries
        .iter()
        .map(|entry| {
            let offset = if entry.contacts_count == 0 {
                0
            } else {
                u32::try_from(cursor).expect("dispatch contact offset exceeds u32")
            };
            cursor = cursor
                .checked_add(entry.contacts_count as usize * contact_size)
                .expect("dispatch contact range overflow");
            DispatchCollisionEntry {
                gc_handle: entry.gc_handle,
                entity_bits: entry.entity_bits,
                other_entity_bits: entry.other_entity_bits,
                contacts_offset: offset,
                contacts_count: entry.contacts_count,
                impulse0: entry.impulse0,
                impulse1: entry.impulse1,
                kind: entry.kind,
            }
        })
        .collect()
}

fn assert_record_range(range: WireRange, record: &DispatchControlRecord, record_size: usize) {
    assert_eq!(range.offset(), record.entries_offset);
    assert_eq!(
        range.length() as usize,
        record.entry_count as usize * record_size
    );
}
