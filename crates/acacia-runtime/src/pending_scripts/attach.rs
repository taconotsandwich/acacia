use super::entries::{
    collect_finalized_script_references, consume_pending_script_records, PendingManagedScriptEntry,
};
use super::response::{
    acacia_last_error_detail, pending_script_attach_keys, record_pending_script_attach_failures,
    take_pending_script_key, validate_managed_play_response_records,
    validate_managed_play_response_shape, ManagedPlayResponseGuard, PendingScriptAttachKey,
    MANAGED_PLAY_RESPONSE_RECORD_SIZE,
};
use super::ManagedScriptAttachReport;

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub(super) struct ManagedScriptAttachScopeResult {
    pub(super) attached: usize,
    pub(super) failed: usize,
}

fn report_managed_play_response_fatal(message: String) {
    acacia_scripting_core::script_fatal::report(
        acacia_scripting_core::script_fatal::EngineAccessFatal {
            violation: acacia_scripting_core::script_fatal::EngineAccessViolation::Unknown,
            entity_bits: 0,
            script_type_id: 0,
            message,
        },
    );
}

pub(super) fn attach_pending_managed_scripts_in_scope(
    world: &mut acacia_ecs::World,
    play: acacia_script_cs::dispatch::ManagedPlayDispatcher,
    buffer: &[u8],
    entries: &[PendingManagedScriptEntry],
    report: &mut ManagedScriptAttachReport,
) -> ManagedScriptAttachScopeResult {
    if entries.is_empty() {
        return ManagedScriptAttachScopeResult::default();
    }

    let mut out_ptr: *mut u8 = std::ptr::null_mut();
    let mut out_len = 0i32;
    let created = unsafe {
        (play.enter)(
            buffer.as_ptr(),
            buffer.len() as i32,
            &mut out_ptr,
            &mut out_len,
        )
    };
    let _response_guard = ManagedPlayResponseGuard::new(out_ptr, play.free);
    if created < 0 {
        tracing::error!("managed play enter failed while attaching node scripts");
        report.failed += entries.len();
        record_pending_script_attach_failures(report, entries, "managed play enter failed");
        return ManagedScriptAttachScopeResult::default();
    }
    let record_count = match validate_managed_play_response_shape(created, out_len, entries.len()) {
        Ok(record_count) => record_count,
        Err(error) => {
            tracing::error!(%error, "managed play enter returned an invalid response");
            report.failed += entries.len();
            record_pending_script_attach_failures(report, entries, &error);
            if created > 0 {
                report_managed_play_response_fatal(error);
            }
            return ManagedScriptAttachScopeResult::default();
        }
    };
    if record_count > 0 && out_ptr.is_null() {
        let error = "managed play enter returned a null response pointer".to_owned();
        tracing::error!(%error, "managed play enter returned an invalid response");
        report.failed += entries.len();
        record_pending_script_attach_failures(report, entries, &error);
        report_managed_play_response_fatal(error);
        return ManagedScriptAttachScopeResult::default();
    }

    // A batch whose scripts the managed host all skipped answers with no
    // records, and the host is free to answer that with a null pointer.
    let response: &mut [u8] = if record_count == 0 {
        &mut []
    } else {
        unsafe { std::slice::from_raw_parts_mut(out_ptr.cast::<u8>(), out_len as usize) }
    };
    let mut pending = pending_script_attach_keys(entries);
    if !response.is_empty() {
        let response_validation = world
            .get_resource::<acacia_scripting_core::ScriptTypeMap>()
            .ok_or_else(|| "no managed script type registry is loaded".to_owned())
            .and_then(|script_types| {
                validate_managed_play_response_records(response, &pending, script_types)
            });
        if let Err(error) = response_validation {
            tracing::error!(%error, "managed play enter returned an invalid response");
            report.failed += entries.len();
            record_pending_script_attach_failures(report, entries, &error);
            report_managed_play_response_fatal(error);
            return ManagedScriptAttachScopeResult::default();
        }
    }

    let mut returned = Vec::new();
    for (record_index, chunk) in response
        .chunks_exact(MANAGED_PLAY_RESPONSE_RECORD_SIZE)
        .enumerate()
    {
        let entity_bits = u64::from_le_bytes(chunk[0..8].try_into().unwrap());
        let type_id = u64::from_le_bytes(chunk[8..16].try_into().unwrap());
        let gc_handle = u64::from_le_bytes(chunk[16..24].try_into().unwrap());
        let pending_key = take_pending_script_key(&mut pending, entity_bits, type_id)
            .expect("validated managed play response contains only requested records");
        returned.push((
            record_index,
            pending_key,
            acacia_script_cs::types::FfiEntity(entity_bits),
            acacia_script_cs::types::FfiScriptTypeId(type_id),
            acacia_script_cs::types::FfiGCHandle(gc_handle),
        ));
    }

    // The managed host warns and skips an authored script it has no factory for
    // -- deleted or renamed since the node was authored -- so its request comes
    // back unanswered. Individually recoverable, unlike every other failure
    // here: the fields stay pending and the player keeps running.
    let mut result = ManagedScriptAttachScopeResult::default();
    for PendingScriptAttachKey {
        entity_bits,
        script_name,
        ..
    } in pending
    {
        result.failed += 1;
        report.missing_scripts += 1;
        report.failed_details.push(format!(
            "{script_name} on entity {entity_bits:#x}: managed play enter did not return an instance"
        ));
    }
    if returned.is_empty() {
        return result;
    }

    let requests = returned
        .iter()
        .map(|(_, _, entity, type_id, gc_handle)| (*entity, *type_id, *gc_handle))
        .collect::<Vec<_>>();
    match unsafe {
        acacia_script_cs::ffi::script::acacia_script_attach_batch_to_world(
            world as *mut acacia_ecs::World,
            &requests,
        )
    } {
        Ok(()) => {
            let successful = returned
                .iter()
                .map(|(_, key, _, _, _)| key.record_key())
                .collect::<Vec<_>>();
            for (record_index, _, _, _, _) in &returned {
                let handle_offset = record_index * MANAGED_PLAY_RESPONSE_RECORD_SIZE + 16;
                response[handle_offset..handle_offset + 8].fill(0);
            }
            result.attached = returned.len();
            let finalized = consume_pending_script_records(world, &successful);
            collect_finalized_script_references(world, finalized, report);
        }
        Err((failed_index, status)) => {
            let detail = acacia_last_error_detail();
            result.failed += returned.len();
            for (index, (_, key, _, _, _)) in returned.iter().enumerate() {
                let reason = if index == failed_index {
                    if detail.is_empty() {
                        format!("{status:?}")
                    } else {
                        format!("{status:?}: {detail}")
                    }
                } else {
                    format!("batch rolled back after {status:?} at response {failed_index}")
                };
                report.failed_details.push(format!(
                    "{} on entity {:#x}: {reason}",
                    key.script_name, key.entity_bits
                ));
            }
            tracing::warn!(
                "failed to attach managed script batch at response {failed_index}: \
                 {status:?}: {detail}"
            );
        }
    }
    result
}
