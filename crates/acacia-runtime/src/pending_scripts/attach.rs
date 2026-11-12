use super::ManagedScriptAttachReport;
use super::entries::{
    PendingManagedScriptEntry, collect_finalized_script_references, consume_pending_script_records,
};
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

use super::response::{
    MANAGED_PLAY_RESPONSE_RECORD_SIZE, PendingScriptAttachKey, PendingScriptOmission,
    acacia_last_error_detail, classify_pending_script_omission, free_managed_play_response,
    pending_script_attach_keys, record_pending_script_attach_failures, take_pending_script_key,
    validate_managed_play_response_records, validate_managed_play_response_shape,
};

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

fn pending_script_omission_detail(
    request: &PendingScriptAttachKey,
    omission: &PendingScriptOmission,
) -> String {
    match omission {
        PendingScriptOmission::MissingFactory => format!(
            "{} on entity {:#x}: no registered managed script factory",
            request.script_name, request.entity_bits
        ),
        PendingScriptOmission::RegisteredFactory => format!(
            "{} on entity {:#x}: registered managed script omitted its play-enter response record",
            request.script_name, request.entity_bits
        ),
        PendingScriptOmission::RegistryIdentityMismatch { registered_name } => format!(
            "{} on entity {:#x}: managed script type {:#x} is registered as {registered_name}",
            request.script_name, request.entity_bits, request.type_id
        ),
    }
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
    let created = acacia_script_cs::ffi::world_ptr::cross_world(world, || {
        // SAFETY: `buffer` stays readable for its length across the call, and
        // the out parameters are live locals the callback writes before it
        // returns.
        unsafe {
            (play.enter)(
                buffer.as_ptr(),
                buffer.len() as i32,
                &mut out_ptr,
                &mut out_len,
            )
        }
    });
    let attached = catch_unwind(AssertUnwindSafe(|| {
        attach_managed_play_response(world, created, out_ptr, out_len, entries, report)
    }));
    free_managed_play_response(world, play.free, out_ptr);
    attached.unwrap_or_else(|payload| resume_unwind(payload))
}

fn attach_managed_play_response(
    world: &mut acacia_ecs::World,
    created: i32,
    out_ptr: *mut u8,
    out_len: i32,
    entries: &[PendingManagedScriptEntry],
    report: &mut ManagedScriptAttachReport,
) -> ManagedScriptAttachScopeResult {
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

    // A batch may answer with no records, and the host is free to represent
    // that with a null pointer. Registry-backed classification below decides
    // whether each absent record is a missing factory or an integrity failure.
    let response: &mut [u8] = if record_count == 0 {
        &mut []
    } else {
        // SAFETY: `out_ptr` and `out_len` are what `play.enter` wrote: managed `PlayModeRuntime`
        // allocates the response with `Marshal.AllocHGlobal`, exclusively for this host, and
        // `free_managed_play_response` releases it only after this function returns.
        // `validate_managed_play_response_shape` proved `out_len` is non-negative and equals
        // `record_count * MANAGED_PLAY_RESPONSE_RECORD_SIZE`, this branch has `record_count > 0`,
        // and the check above rejected a null `out_ptr`; `u8` needs no alignment.
        unsafe { std::slice::from_raw_parts_mut(out_ptr.cast::<u8>(), out_len as usize) }
    };
    let mut pending = pending_script_attach_keys(entries);
    let response_validation = world
        .get_resource::<acacia_scripting_core::ScriptTypeMap>()
        .ok_or_else(|| "no managed script type registry is loaded".to_owned())
        .and_then(|script_types| {
            validate_managed_play_response_records(response, &pending, &script_types)
        });
    if let Err(error) = response_validation {
        tracing::error!(%error, "managed play enter returned an invalid response");
        report.failed += entries.len();
        record_pending_script_attach_failures(report, entries, &error);
        report_managed_play_response_fatal(error);
        return ManagedScriptAttachScopeResult::default();
    }

    let mut returned = Vec::new();
    for (record_index, chunk) in response
        .as_chunks::<MANAGED_PLAY_RESPONSE_RECORD_SIZE>()
        .0
        .iter()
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

    let omissions = {
        let script_types = world
            .get_resource::<acacia_scripting_core::ScriptTypeMap>()
            .expect("managed response validation requires a script type registry");
        pending
            .into_iter()
            .map(|request| {
                let omission = classify_pending_script_omission(&request, &script_types);
                (request, omission)
            })
            .collect::<Vec<_>>()
    };
    let has_integrity_omission = omissions
        .iter()
        .any(|(_, omission)| !matches!(omission, PendingScriptOmission::MissingFactory));
    if has_integrity_omission {
        let fatal_details = omissions
            .iter()
            .filter(|(_, omission)| !matches!(omission, PendingScriptOmission::MissingFactory))
            .map(|(request, omission)| pending_script_omission_detail(request, omission))
            .collect::<Vec<_>>()
            .join("; ");
        tracing::error!(
            diagnostic = %fatal_details,
            "managed play enter omitted a registered script response"
        );
        report.failed += entries.len();
        for (_, request, _, _, _) in &returned {
            report.failed_details.push(format!(
                "{} on entity {:#x}: managed play-enter batch rejected after integrity failure: {fatal_details}",
                request.script_name, request.entity_bits
            ));
        }
        for (request, omission) in omissions {
            if matches!(omission, PendingScriptOmission::MissingFactory) {
                report.missing_scripts += 1;
            }
            report
                .failed_details
                .push(pending_script_omission_detail(&request, &omission));
        }
        return ManagedScriptAttachScopeResult::default();
    }

    // Only registry-confirmed missing factories are recoverable. Their fields
    // stay pending for a later registration/reload and the player may continue.
    let mut result = ManagedScriptAttachScopeResult::default();
    for (request, omission) in omissions {
        debug_assert_eq!(omission, PendingScriptOmission::MissingFactory);
        result.failed += 1;
        report.missing_scripts += 1;
        report
            .failed_details
            .push(pending_script_omission_detail(&request, &omission));
    }
    if returned.is_empty() {
        return result;
    }

    let requests = returned
        .iter()
        .map(|(_, _, entity, type_id, gc_handle)| (*entity, *type_id, *gc_handle))
        .collect::<Vec<_>>();
    match acacia_script_cs::ffi::script::acacia_script_attach_batch_to_world(world, &requests) {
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
