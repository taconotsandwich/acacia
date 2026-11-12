use std::cell::RefCell;
use std::sync::Mutex;

use crate::script_fatal::{self, EngineAccessFatal, EngineAccessViolation};
use crate::script_packet::{PACKET_FLAG_RESPONSE, PacketHeader};

use super::*;

thread_local! {
    // Per thread, because tests run in parallel and more than one of them
    // dispatches through `echo_dispatch`, which runs on the dispatching thread.
    static OBSERVED: RefCell<Vec<(ScriptDispatchControl, u64)>> = const { RefCell::new(Vec::new()) };
}
static WORKER_SERIALS: Mutex<Vec<u64>> = Mutex::new(Vec::new());

unsafe extern "C" fn echo_dispatch(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    // SAFETY: Every test hands `echo_dispatch` only to `ManagedControlPacket::dispatch`, which
    // passes its own `packet` `Vec`, resized to the full capacity (at most `MAX_PACKET_BYTES`) and
    // filled with the encoded request, as `packet_ptr` with that exact length, exclusively borrowed
    // until this callback returns.
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let view = PacketView::decode_request(packet).unwrap();
    let request = view.header();
    let records = view
        .records::<DispatchControlRecord>(
            request.records_offset,
            request.record_count,
            "lifecycle controls",
        )
        .unwrap();
    assert_eq!(records.len(), 1);
    let entries = view
        .records::<DispatchLifecycleEntry>(
            records[0].entries_offset,
            records[0].entry_count,
            "lifecycle entries",
        )
        .unwrap();
    assert!(!entries.is_empty());
    OBSERVED.with_borrow_mut(|observed| {
        observed.push((records[0].control, records[0].dispatch_serial));
    });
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

unsafe extern "C" fn worker_dispatch(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    // SAFETY: `worker_dispatch` runs only as the callback of the per-worker
    // `ManagedControlPacket::dispatch` call, so `packet_ptr`/`packet_len` are that packet's own
    // initialized `Vec` buffer and full length, owned by the worker thread and borrowed exclusively
    // for this call.
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let view = PacketView::decode_request(packet).unwrap();
    let request = view.header();
    let records = view
        .records::<DispatchControlRecord>(
            request.records_offset,
            request.record_count,
            "lifecycle controls",
        )
        .unwrap();
    assert_eq!(records.len(), 1);
    WORKER_SERIALS
        .lock()
        .unwrap()
        .push(records[0].dispatch_serial);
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

unsafe extern "C" fn fatal_ok_dispatch(packet_ptr: *mut u8, packet_len: u32) -> u32 {
    script_fatal::report(EngineAccessFatal {
        violation: EngineAccessViolation::OffThread,
        entity_bits: 0x1234,
        script_type_id: 0x5678,
        message: "fatal context before dispatch panic".to_owned(),
    });
    // SAFETY: `fatal_ok_dispatch` is called only by `ManagedControlPacket::dispatch`, which lends
    // its encoded request `Vec` as `packet_ptr` with its full writable length `packet_len`; the
    // earlier fatal report does not touch that buffer, so the borrow here is the only one.
    let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
    let request = PacketView::decode_request(packet).unwrap().header();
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

fn entry(value: u64) -> DispatchLifecycleEntry {
    DispatchLifecycleEntry {
        gc_handle: value,
        entity_bits: value + 1,
        script_type_id: value + 2,
    }
}

#[test]
fn lifecycle_packet_round_trips_without_world_state() {
    OBSERVED.with_borrow_mut(Vec::clear);
    let mut packet = ManagedControlPacket::default();
    packet
        .dispatch(
            echo_dispatch,
            17,
            ScriptDispatchControl::Awake,
            &[entry(1), entry(4)],
        )
        .unwrap();

    assert_eq!(packet.crossing_count(), 1);
    assert!(packet.crossing_bytes() >= MIN_PACKET_CAPACITY as u64);
    let observed = OBSERVED.with_borrow(Vec::clone);
    assert_eq!(observed.len(), 1);
    assert_eq!(observed[0].0, ScriptDispatchControl::Awake);
    assert_ne!(observed[0].1, 0);
}

#[test]
fn worker_owned_packets_receive_distinct_dispatch_serials() {
    WORKER_SERIALS.lock().unwrap().clear();
    let workers = (1..=16)
        .map(|value| {
            std::thread::spawn(move || {
                ManagedControlPacket::default()
                    .dispatch(
                        worker_dispatch,
                        23,
                        ScriptDispatchControl::Enable,
                        &[entry(value)],
                    )
                    .unwrap();
            })
        })
        .collect::<Vec<_>>();
    for worker in workers {
        worker.join().unwrap();
    }

    let mut serials = WORKER_SERIALS.lock().unwrap().clone();
    serials.sort_unstable();
    serials.dedup();
    assert_eq!(serials.len(), 16);
}

#[test]
fn lifecycle_packet_rejects_response_identity_mismatch() {
    unsafe extern "C" fn wrong_identity(packet_ptr: *mut u8, packet_len: u32) -> u32 {
        // SAFETY: `wrong_identity` is only passed to `ManagedControlPacket::dispatch` below, so
        // `packet_ptr` and `packet_len` cover that packet's whole initialized `Vec` (resized to at
        // most `MAX_PACKET_BYTES`), which nothing else touches until the callback returns.
        let packet = unsafe { std::slice::from_raw_parts_mut(packet_ptr, packet_len as usize) };
        let request = PacketView::decode_request(packet).unwrap().header();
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
            request_id: request.request_id + 1,
            transaction_id: 0,
            storage_epoch: request.storage_epoch,
        }
        .encode(packet)
        .unwrap();
        u32::from(PacketStatus::Ok)
    }

    let error = ManagedControlPacket::default()
        .dispatch(
            wrong_identity,
            9,
            ScriptDispatchControl::Destroy,
            &[entry(7)],
        )
        .unwrap_err();
    assert!(error.to_string().contains("identity"));
}

#[test]
fn panicking_dispatch_drains_fatal_before_next_dispatch_on_same_thread() {
    script_fatal::clear();
    let mut packet = ManagedControlPacket::default();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        packet
            .dispatch(
                fatal_ok_dispatch,
                29,
                ScriptDispatchControl::Enable,
                &[entry(11)],
            )
            .unwrap();
    }));
    let payload = result.expect_err("reported fatal must panic after an OK response");
    let message = payload
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| payload.downcast_ref::<&str>().copied())
        .unwrap_or("non-string panic payload");
    assert!(message.contains("fatal context before dispatch panic"));
    assert!(!script_fatal::is_pending());

    packet
        .dispatch(
            echo_dispatch,
            29,
            ScriptDispatchControl::Enable,
            &[entry(11)],
        )
        .unwrap();
    assert!(!script_fatal::is_pending());
}
