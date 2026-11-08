use super::*;

pub(crate) fn fetch_packet(
    owner: OwnerKey,
    known_owner_revision: u64,
    flags: u16,
    field_ids: &[u32],
    request_id: u64,
    capacity: usize,
) -> Vec<u8> {
    let ids_offset = if field_ids.is_empty() { 0 } else { 128 };
    let used = 128 + field_ids.len() * 4;
    assert!(capacity >= used);
    let mut packet = vec![0; capacity];
    FetchQuery {
        owner,
        known_owner_revision,
        field_ids_offset: ids_offset,
        field_count: field_ids.len() as u16,
        flags,
    }
    .encode(&mut packet[64..128])
    .unwrap();
    for (index, field_id) in field_ids.iter().enumerate() {
        packet[128 + index * 4..132 + index * 4].copy_from_slice(&field_id.to_le_bytes());
    }
    let mut header = PacketHeader::request(Opcode::Fetch, request_id);
    header.used_bytes = used as u32;
    header.record_count = 1;
    header.records_offset = 64;
    if !field_ids.is_empty() {
        header.payload_offset = 128;
        header.payload_length = (field_ids.len() * 4) as u32;
    }
    header.encode(&mut packet).unwrap();
    packet
}

pub(crate) fn install_packet(records: &[InstallHandleRecord], request_id: u64) -> Vec<u8> {
    let used = 64 + records.len() * InstallHandleRecord::SIZE;
    let mut packet = vec![0; used];
    for (index, record) in records.iter().enumerate() {
        let start = 64 + index * InstallHandleRecord::SIZE;
        record
            .encode(&mut packet[start..start + InstallHandleRecord::SIZE])
            .unwrap();
    }
    let mut header = PacketHeader::request(Opcode::InstallHandles, request_id);
    header.used_bytes = used as u32;
    header.record_count = records.len() as u32;
    header.records_offset = 64;
    header.encode(&mut packet).unwrap();
    packet
}

pub(crate) fn patch_packet(
    owner: OwnerKey,
    expected_owner_revision: u64,
    field_id: u32,
    expected_field_revision: u64,
    value: &[u8],
    request_id: u64,
) -> Vec<u8> {
    let used = 160 + value.len();
    let mut packet = vec![0; used];
    PatchOwnerRecord {
        owner,
        expected_owner_revision,
        patches_offset: 128,
        patch_count: 1,
    }
    .encode(&mut packet[64..128])
    .unwrap();
    NonReferencePatch {
        field_id,
        flags: 0,
        expected_field_revision,
        value_offset: 160,
        value_length: value.len() as u32,
    }
    .encode(&mut packet[128..160])
    .unwrap();
    packet[160..used].copy_from_slice(value);
    let mut header = PacketHeader::request(Opcode::PatchNonReference, request_id);
    header.used_bytes = used as u32;
    header.record_count = 1;
    header.records_offset = 64;
    header.payload_offset = 128;
    header.payload_length = (used - 128) as u32;
    header.encode(&mut packet).unwrap();
    packet
}

pub(crate) fn patch_limit_packet(owner: OwnerKey, request_id: u64) -> Vec<u8> {
    let mut packet = vec![0; 128];
    PatchOwnerRecord {
        owner,
        expected_owner_revision: 2,
        patches_offset: 128,
        patch_count: 1,
    }
    .encode(&mut packet[64..128])
    .unwrap();
    packet[124..128].copy_from_slice(&4097u32.to_le_bytes());
    let mut header = PacketHeader::request(Opcode::PatchNonReference, request_id);
    header.used_bytes = 128;
    header.record_count = 1;
    header.records_offset = 64;
    header.encode(&mut packet).unwrap();
    packet
}

pub(crate) fn exchange(world: &mut World, packet: Vec<u8>) -> PacketView<'static> {
    exchange_with_return(world, packet).1
}

pub(crate) fn exchange_with_return(
    world: &mut World,
    packet: Vec<u8>,
) -> (u32, PacketView<'static>) {
    enter_world(world, |_| send_packet(packet)).expect("no world is bound")
}

/// Sends a packet from a managed callback that already runs inside a
/// crossing of the dispatching world.
pub(crate) fn managed_exchange(packet: Vec<u8>) -> PacketView<'static> {
    send_packet(packet).1
}

fn send_packet(mut packet: Vec<u8>) -> (u32, PacketView<'static>) {
    // SAFETY: `packet` is a live, writable buffer of the passed length for
    // the whole call.
    let returned = unsafe {
        acacia_script_exchange(packet.as_mut_ptr(), u32::try_from(packet.len()).unwrap())
    };
    let packet = Box::leak(packet.into_boxed_slice());
    let view = PacketView::decode_response(packet).unwrap();
    assert_eq!(returned, u32::from(view.header().status));
    (returned, view)
}

pub(crate) fn owner_bytes(owner: OwnerKey) -> [u8; 48] {
    let mut bytes = [0; 48];
    owner.encode(&mut bytes).unwrap();
    bytes
}

pub(crate) fn response_detail(view: &PacketView<'_>) -> String {
    let header = view.header();
    view.utf8(
        header.payload_offset,
        header.payload_length,
        "test response detail",
    )
    .unwrap_or("")
    .to_owned()
}
