use acacia_ecs::World;

use crate::script_packet::{PacketStatus, PacketView, ScriptStorageEpoch};

use super::ManagedDispatchState;

pub(super) fn invoke(
    callback: crate::dispatch::ManagedScriptDispatchPacketFn,
    state: &mut ManagedDispatchState,
    request: crate::script_packet::PacketHeader,
    storage_epoch: u64,
) {
    state.crossing_count = state
        .crossing_count
        .checked_add(1)
        .expect("managed dispatch crossing count overflow");
    state.crossing_bytes = state
        .crossing_bytes
        .checked_add(state.packet.len() as u64)
        .expect("managed dispatch byte count overflow");
    let fatal_scope = crate::script_fatal::DispatchFatalScope::enter();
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
        return;
    }
    let detail = response
        .utf8(
            header.payload_offset,
            header.payload_length,
            "managed dispatch error",
        )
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
    match world
        .get_resource_mut::<ScriptStorageEpoch>()
        .expect("managed dispatch requires ScriptStorageEpoch")
        .claim_for_dispatch()
    {
        Ok(epoch) => epoch.get(),
        Err(error) => {
            let message =
                format!("script storage epoch exhausted before managed dispatch: {error}");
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
