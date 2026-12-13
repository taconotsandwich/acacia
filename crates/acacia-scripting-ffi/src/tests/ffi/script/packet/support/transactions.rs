use super::*;

pub(crate) fn prepare_packet(
    owner: OwnerKey,
    expected_owner_revision: u64,
    request_id: u64,
    capacity: usize,
) -> Vec<u8> {
    prepare_patch_packet(
        owner,
        expected_owner_revision,
        1,
        0,
        1,
        1,
        0u64.to_le_bytes().to_vec(),
        request_id,
        capacity,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn prepare_patch_packet(
    owner: OwnerKey,
    expected_owner_revision: u64,
    expected_graph_revision: u64,
    external_table_owner_id: u64,
    field_id: u32,
    field_revision: u64,
    replacement: Vec<u8>,
    request_id: u64,
    capacity: usize,
) -> Vec<u8> {
    prepare_patches_packet(
        owner,
        expected_owner_revision,
        expected_graph_revision,
        external_table_owner_id,
        &[(field_id, field_revision, replacement)],
        request_id,
        capacity,
    )
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn prepare_patches_packet(
    owner: OwnerKey,
    expected_owner_revision: u64,
    expected_graph_revision: u64,
    external_table_owner_id: u64,
    patches: &[(u32, u64, Vec<u8>)],
    request_id: u64,
    capacity: usize,
) -> Vec<u8> {
    assert!(!patches.is_empty());
    assert!(patches.windows(2).all(|pair| pair[0].0 < pair[1].0));
    let replacements_offset = 160 + patches.len() * MutationPatch::SIZE;
    let used = patches
        .iter()
        .try_fold(replacements_offset, |cursor, (_, _, replacement)| {
            cursor
                .checked_add(7)
                .map(|cursor| cursor & !7)
                .and_then(|cursor| cursor.checked_add(replacement.len()))
        })
        .unwrap();
    assert!(capacity >= used);
    let mut packet = vec![0; capacity];
    PrepareSourceRecord {
        owner,
        expected_owner_revision,
        expected_graph_revision,
        external_table_owner_id,
        patches_offset: 160,
        patch_count: patches.len() as u32,
        nodes_offset: 0,
        node_count: 0,
        node_fields_offset: 0,
        node_field_count: 0,
    }
    .encode(&mut packet[64..160])
    .unwrap();
    let mut replacement_cursor = replacements_offset;
    for (index, (field_id, field_revision, replacement)) in patches.iter().enumerate() {
        replacement_cursor = replacement_cursor.checked_add(7).unwrap() & !7;
        MutationPatch {
            field_id: *field_id,
            flags: PATCH_FLAG_DETACHED_REFERENCE_IDS,
            expected_field_revision: *field_revision,
            replacement_offset: replacement_cursor as u32,
            replacement_length: replacement.len() as u32,
        }
        .encode(&mut packet[160 + index * MutationPatch::SIZE..160 + (index + 1) * MutationPatch::SIZE])
        .unwrap();
        let replacement_end = replacement_cursor + replacement.len();
        packet[replacement_cursor..replacement_end].copy_from_slice(replacement);
        replacement_cursor = replacement_end;
    }
    let mut header = PacketHeader::request(Opcode::Prepare, request_id);
    header.used_bytes = used as u32;
    header.record_count = 1;
    header.records_offset = 64;
    header.payload_offset = 160;
    header.payload_length = (used - 160) as u32;
    header.encode(&mut packet).unwrap();
    packet
}

pub(crate) struct TestAdoptionField<'a> {
    pub(crate) local_reference_id: u32,
    pub(crate) field_id: u32,
    pub(crate) flags: u32,
    pub(crate) data: &'a [u8],
}

pub(crate) fn prepare_adoption_packet(
    owner: OwnerKey,
    expected_owner_revision: u64,
    expected_graph_revision: u64,
    field_revision: u64,
    expected_reference_layout: u64,
    request_id: u64,
) -> Vec<u8> {
    prepare_adoption_packet_with_fields(
        owner,
        expected_owner_revision,
        expected_graph_revision,
        field_revision,
        expected_reference_layout,
        &[],
        request_id,
    )
}

pub(crate) fn prepare_adoption_packet_with_fields(
    owner: OwnerKey,
    expected_owner_revision: u64,
    expected_graph_revision: u64,
    field_revision: u64,
    expected_reference_layout: u64,
    fields: &[TestAdoptionField<'_>],
    request_id: u64,
) -> Vec<u8> {
    let node_fields_offset = if fields.is_empty() { 0 } else { 232 };
    let mut cursor = 232 + fields.len() * AdoptionField::SIZE;
    let replacement_offset = cursor;
    cursor += 8;
    let fixed_offset = cursor;
    cursor += 16;
    let mut field_ranges = Vec::with_capacity(fields.len());
    for field in fields {
        if field.data.is_empty() {
            field_ranges.push((0u32, 0u32));
        } else {
            cursor = (cursor + 7) & !7;
            let data_offset = cursor as u32;
            let data_length = field.data.len() as u32;
            cursor += field.data.len();
            field_ranges.push((data_offset, data_length));
        }
    }
    let used = cursor;
    let mut packet = vec![0; used.max(512)];
    PrepareSourceRecord {
        owner,
        expected_owner_revision,
        expected_graph_revision,
        external_table_owner_id: 0,
        patches_offset: 160,
        patch_count: 1,
        nodes_offset: 192,
        node_count: 1,
        node_fields_offset,
        node_field_count: fields.len() as u32,
    }
    .encode(&mut packet[64..160])
    .unwrap();
    MutationPatch {
        field_id: 1,
        flags: PATCH_FLAG_DETACHED_REFERENCE_IDS,
        expected_field_revision: field_revision,
        replacement_offset: replacement_offset as u32,
        replacement_length: 8,
    }
    .encode(&mut packet[160..192])
    .unwrap();
    AdoptionNode {
        local_reference_id: 1,
        dynamic_start: 0,
        concrete_type_id: REFERENCE_TYPE,
        expected_layout_id: expected_reference_layout,
        fixed_offset: fixed_offset as u32,
        fixed_length: 16,
        dynamic_count: fields.len() as u32,
    }
    .encode(&mut packet[192..232])
    .unwrap();
    for (index, (field, &(data_offset, data_length))) in fields.iter().zip(&field_ranges).enumerate() {
        let record_start = 232 + index * AdoptionField::SIZE;
        AdoptionField {
            local_reference_id: field.local_reference_id,
            field_id: field.field_id,
            data_offset,
            data_length,
            flags: 0,
        }
        .encode(&mut packet[record_start..record_start + AdoptionField::SIZE])
        .unwrap();
        if field.flags != 0 {
            packet[record_start + 16..record_start + 20].copy_from_slice(&field.flags.to_le_bytes());
        }
        if !field.data.is_empty() {
            let start = data_offset as usize;
            packet[start..start + field.data.len()].copy_from_slice(field.data);
        }
    }
    packet[replacement_offset..replacement_offset + 8].copy_from_slice(&1u64.to_le_bytes());
    let mut header = PacketHeader::request(Opcode::Prepare, request_id);
    header.used_bytes = used as u32;
    header.record_count = 1;
    header.records_offset = 64;
    header.payload_offset = 160;
    header.payload_length = (used - 160) as u32;
    header.encode(&mut packet).unwrap();
    packet
}

pub(crate) fn prepare_fixed_and_dynamic_adoption_packet(
    owner: OwnerKey,
    expected_reference_layout: u64,
    request_id: u64,
) -> Vec<u8> {
    let used = 296usize;
    let mut packet = vec![0; 512];
    PrepareSourceRecord {
        owner,
        expected_owner_revision: 1,
        expected_graph_revision: 1,
        external_table_owner_id: 0,
        patches_offset: 160,
        patch_count: 2,
        nodes_offset: 224,
        node_count: 1,
        node_fields_offset: 0,
        node_field_count: 0,
    }
    .encode(&mut packet[64..160])
    .unwrap();
    for (index, field_id) in [1, 2].into_iter().enumerate() {
        MutationPatch {
            field_id,
            flags: PATCH_FLAG_DETACHED_REFERENCE_IDS,
            expected_field_revision: 1,
            replacement_offset: 264 + index as u32 * 8,
            replacement_length: 8,
        }
        .encode(&mut packet[160 + index * 32..192 + index * 32])
        .unwrap();
    }
    AdoptionNode {
        local_reference_id: 1,
        dynamic_start: 0,
        concrete_type_id: REFERENCE_TYPE,
        expected_layout_id: expected_reference_layout,
        fixed_offset: 280,
        fixed_length: 16,
        dynamic_count: 0,
    }
    .encode(&mut packet[224..264])
    .unwrap();
    packet[264..272].copy_from_slice(&1u64.to_le_bytes());
    packet[272..280].copy_from_slice(&1u64.to_le_bytes());
    let mut header = PacketHeader::request(Opcode::Prepare, request_id);
    header.used_bytes = used as u32;
    header.record_count = 1;
    header.records_offset = 64;
    header.payload_offset = 160;
    header.payload_length = 136;
    header.encode(&mut packet).unwrap();
    packet
}

pub(crate) fn transaction_header(opcode: Opcode, request_id: u64, transaction_id: u64, capacity: usize) -> Vec<u8> {
    let mut packet = vec![0; capacity];
    let mut header = PacketHeader::request(opcode, request_id);
    header.transaction_id = transaction_id;
    header.encode(&mut packet).unwrap();
    packet
}

pub(crate) fn commit_packet(
    plan: Digest128,
    retirement: Digest128,
    transaction_id: u64,
    request_id: u64,
    validated_retirement_count: u32,
    handles: &[CommitHandleRecord],
) -> Vec<u8> {
    let handles_offset = if handles.is_empty() { 0 } else { 112 };
    let used = 112 + handles.len() * CommitHandleRecord::SIZE;
    let mut packet = vec![0; used];
    CommitBody {
        plan_digest: plan,
        retirement_ack_digest: retirement,
        handles_offset,
        handle_count: handles.len() as u32,
        validated_retirement_count,
        flags: 0,
    }
    .encode(&mut packet[64..112])
    .unwrap();
    for (index, handle) in handles.iter().enumerate() {
        let start = 112 + index * CommitHandleRecord::SIZE;
        handle
            .encode(&mut packet[start..start + CommitHandleRecord::SIZE])
            .unwrap();
    }
    let mut header = PacketHeader::request(Opcode::Commit, request_id);
    header.transaction_id = transaction_id;
    header.used_bytes = used as u32;
    header.record_count = 1;
    header.records_offset = 64;
    if !handles.is_empty() {
        header.payload_offset = 112;
        header.payload_length = (used - 112) as u32;
    }
    header.encode(&mut packet).unwrap();
    packet
}
