use std::sync::{Mutex, MutexGuard};

use acacia_scripting_core::script_packet::{
    PACKET_FLAG_FATAL, PACKET_FLAG_RESPONSE, PACKET_HEADER_BYTES, PacketHeader, PacketStatus, PacketView,
};

static MANAGED_PLAY_TEST_SERIAL: Mutex<()> = Mutex::new(());

pub(crate) struct ManagedPlayTestGuard {
    _serial: MutexGuard<'static, ()>,
}

impl Drop for ManagedPlayTestGuard {
    fn drop(&mut self) {
        super::play::reset_managed_play_for_tests();
    }
}

pub(crate) fn enter_managed_play_test() -> ManagedPlayTestGuard {
    let serial = MANAGED_PLAY_TEST_SERIAL
        .lock()
        .unwrap_or_else(|poison| poison.into_inner());
    super::play::reset_managed_play_for_tests();
    ManagedPlayTestGuard { _serial: serial }
}

/// Start managed play on `app`, whose world is already loaded: load the scripts
/// built into `scripts_dir`, then attach the ones the world's nodes carry.
#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn start_managed_play(app: &mut acacia_app::App, scripts_dir: &std::path::Path) {
    assert!(
        super::load_managed_play(app, scripts_dir, &[]).expect("load the managed scripts"),
        "{} holds no managed scripts",
        scripts_dir.display()
    );
    super::attach_managed_play(app).expect("attach the world's managed scripts");
}

/// A script dispatch mock that accepts every request with an empty `Ok`
/// response.
///
/// # Safety
///
/// `packet_ptr` must point to `packet_len` writable bytes that hold a valid
/// request packet.
pub(crate) unsafe extern "C" fn accept_dispatch_packet(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    // SAFETY: the caller passes `packet_len` writable bytes at `packet_ptr`.
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let request = PacketView::decode_request(packet)
        .expect("valid test dispatch packet")
        .header();
    write_test_dispatch_response(packet, request, PacketStatus::Ok, false, "")
}

/// Overwrite `packet` with the response to `request`: `status`, the fatal
/// flag when `fatal` is set, and `detail` as the payload. Returns `status`.
pub(crate) fn write_test_dispatch_response(
    packet: &mut [u8],
    request: PacketHeader,
    status: PacketStatus,
    fatal: bool,
    detail: &str,
) -> u32 {
    packet.fill(0);
    let detail_bytes = detail.as_bytes();
    if !detail_bytes.is_empty() {
        packet[PACKET_HEADER_BYTES..PACKET_HEADER_BYTES + detail_bytes.len()].copy_from_slice(detail_bytes);
    }
    let used_bytes = u32::try_from(PACKET_HEADER_BYTES + detail_bytes.len()).unwrap();
    PacketHeader {
        opcode: request.opcode,
        flags: PACKET_FLAG_RESPONSE | if fatal { PACKET_FLAG_FATAL } else { 0 },
        status,
        used_bytes,
        required_bytes: used_bytes,
        record_count: 0,
        records_offset: 0,
        payload_offset: if detail_bytes.is_empty() {
            0
        } else {
            PACKET_HEADER_BYTES as u32
        },
        payload_length: detail_bytes.len() as u32,
        request_id: request.request_id,
        transaction_id: 0,
        storage_epoch: request.storage_epoch,
    }
    .encode(packet)
    .unwrap();
    u32::from(status)
}
