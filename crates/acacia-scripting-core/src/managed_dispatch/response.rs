use acacia_ecs::World;

use crate::script_mutation::claim_script_storage_epoch_for_dispatch;
use crate::script_packet::{PacketStatus, PacketView};

use super::ManagedDispatchState;

pub(super) fn invoke(
    callback: crate::dispatch::ManagedScriptDispatchPacketFn,
    state: &mut ManagedDispatchState,
    request: crate::script_packet::PacketHeader,
    storage_epoch: u64,
    expects_outcome: bool,
) -> u32 {
    state.crossing_count = state
        .crossing_count
        .checked_add(1)
        .expect("managed dispatch crossing count overflow");
    state.crossing_bytes = state
        .crossing_bytes
        .checked_add(state.packet.len() as u64)
        .expect("managed dispatch byte count overflow");
    let fatal_scope = crate::script_fatal::DispatchFatalScope::enter();
    // SAFETY: Both callers (`dispatch_phase_unflushed` and the control dispatch) size
    // `state.packet` with `ensure_capacity`, which asserts at most `MAX_PACKET_BYTES` (16 MiB, so
    // the `u32` cast is exact), then encode the request into it, as `ManagedScriptDispatchPacketFn`
    // requires of its packet and full writable capacity. `state` was removed from the world for the
    // crossing, so this `&mut` is the only path to the buffer while the callback runs.
    let returned = unsafe { callback(state.packet.as_mut_ptr(), state.packet.len() as u32) };
    let fatal = fatal_scope.take();
    let response = PacketView::decode_response(&state.packet).unwrap_or_else(|error| {
        panic!(
            "{}",
            crate::script_fatal::with_fatal_context(
                format!("managed dispatch returned a malformed packet: {error}"),
                fatal.as_ref(),
            )
        )
    });
    let header = response.header();
    if returned != u32::from(header.status) {
        panic!(
            "{}",
            crate::script_fatal::with_fatal_context(
                format!(
                    "managed dispatch return {returned} disagrees with response status {}",
                    u32::from(header.status)
                ),
                fatal.as_ref(),
            )
        );
    }
    if header.opcode != request.opcode
        || header.request_id != request.request_id
        || header.transaction_id != 0
        || header.storage_epoch != storage_epoch
    {
        panic!(
            "{}",
            crate::script_fatal::with_fatal_context(
                "managed dispatch response identity does not match its request".to_owned(),
                fatal.as_ref(),
            )
        );
    }
    if header.status == PacketStatus::Ok {
        if expects_outcome {
            let start = crate::script_packet::PACKET_HEADER_BYTES;
            assert_eq!(header.records_offset, 0);
            assert_eq!(header.record_count, 0);
            assert_eq!(header.payload_offset as usize, start);
            assert_eq!(header.payload_length, 4);
            assert_eq!(header.used_bytes as usize, start + 4);
            let word = u32::from_le_bytes(state.packet[start..start + 4].try_into().unwrap());
            assert_eq!(word & !7, 0, "invalid UI dispatch outcome flags");
            crate::script_fatal::bail_with_fatal(fatal);
            return word;
        }
        response.validate_empty_body().unwrap_or_else(|error| {
            panic!(
                "{}",
                crate::script_fatal::with_fatal_context(
                    format!("successful managed dispatch response has a body: {error}"),
                    fatal.as_ref(),
                )
            )
        });
        crate::script_fatal::bail_with_fatal(fatal);
        return 0;
    }
    let detail = response
        .utf8(header.payload_offset, header.payload_length, "managed dispatch error")
        .unwrap_or("managed dispatch returned invalid UTF-8 detail");
    panic!(
        "{}",
        crate::script_fatal::with_fatal_context(
            format!("managed dispatch failed with {:?}: {detail}", header.status),
            fatal.as_ref(),
        )
    );
}

pub(super) fn claim_storage_epoch(world: &mut World) -> u64 {
    match claim_script_storage_epoch_for_dispatch(world) {
        Ok(epoch) => epoch.value(),
        Err(error) => {
            let message = format!("script storage epoch exhausted before managed dispatch: {error}");
            crate::script_fatal::report(crate::script_fatal::EngineAccessFatal {
                violation: crate::script_fatal::EngineAccessViolation::Unknown,
                entity_bits: 0,
                script_type_id: 0,
                message: message.clone(),
            });
            panic!("{message}");
        }
    }
}
