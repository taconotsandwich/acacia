mod entries;
mod ordering;
mod response;

#[cfg(test)]
mod tests;

#[cfg(test)]
use entries::canonicalize_pending_script_component;
use entries::{
    canonicalize_pending_script_names, collect_finalized_script_references,
    collect_pending_managed_script_entries, consume_pending_script_records,
    encode_pending_managed_script_entries,
};
use response::{
    acacia_last_error_detail, pending_script_attach_keys, record_pending_script_attach_failures,
    take_pending_script_key, validate_managed_play_response_records,
    validate_managed_play_response_shape, ManagedPlayResponseGuard, PendingScriptAttachKey,
    MANAGED_PLAY_RESPONSE_RECORD_SIZE,
};

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(crate) struct ManagedScriptAttachReport {
    pub(crate) attempted: usize,
    pub(crate) attached: usize,
    pub(crate) failed: usize,
    pub(crate) attempted_names: Vec<String>,
    pub(crate) failed_details: Vec<String>,
}

/// Instantiate and attach managed scripts authored in node data, consuming the
/// `PendingScriptFields` the node loader stamped on spawned entities. Called
/// once at boot after `load_startup_node`, and again every frame at
/// `Phase::PostRender` so node assets spawned at runtime (`World.Spawn` from a
/// script) get their authored scripts too. Each load batch completes Awake and
/// Enable waves before Start enters the recurring script graph.
pub(crate) fn attach_pending_managed_scripts(world: &mut acacia_ecs::World) {
    let _ = attach_pending_managed_scripts_report(world);
}

pub(crate) fn attach_pending_managed_scripts_report(
    world: &mut acacia_ecs::World,
) -> ManagedScriptAttachReport {
    let name_collisions = canonicalize_pending_script_names(world);
    let (entries, skipped, ordering_failures) =
        collect_pending_managed_script_entries(world, &name_collisions);
    if entries.is_empty()
        && name_collisions.is_empty()
        && skipped.is_empty()
        && ordering_failures.is_empty()
    {
        return ManagedScriptAttachReport::default();
    }
    let name_collision_count = name_collisions
        .iter()
        .map(|collision| collision.authored_names.len())
        .sum::<usize>();
    let mut attempted_names = entries
        .iter()
        .map(|entry| entry.script_name.clone())
        .collect::<Vec<_>>();
    attempted_names.extend(
        name_collisions
            .iter()
            .flat_map(|collision| collision.authored_names.iter().cloned()),
    );
    attempted_names.extend(ordering_failures.iter().flat_map(|failure| {
        failure
            .entries
            .iter()
            .map(|entry| entry.script_name.clone())
    }));
    let mut failed_details = name_collisions
        .iter()
        .flat_map(|collision| {
            collision.authored_names.iter().map(|authored_name| {
                format!(
                    "{authored_name} on entity {:#x}: canonical script name {:?} also resolves from [{}]",
                    collision.entity_bits,
                    collision.canonical_name,
                    collision.authored_names.join(", ")
                )
            })
        })
        .collect::<Vec<_>>();
    for failure in &ordering_failures {
        let blocked = failure.blocked_names.join(", ");
        failed_details.extend(failure.entries.iter().map(|entry| {
            format!(
                "{} on entity {:#x}: required-script graph contains a cycle or depends on one among [{}]",
                entry.script_name, failure.entity_bits, blocked
            )
        }));
    }
    let ordering_failure_count = ordering_failures
        .iter()
        .map(|failure| failure.entries.len())
        .sum::<usize>();
    let mut report = ManagedScriptAttachReport {
        attempted: entries.len() + name_collision_count + ordering_failure_count,
        attached: 0,
        failed: name_collision_count + ordering_failure_count,
        attempted_names,
        failed_details,
    };

    if entries.is_empty() && skipped.is_empty() {
        return report;
    }

    let Some(play) = world
        .get_resource::<acacia_scripting::dispatch::ManagedPlayDispatcher>()
        .copied()
    else {
        if !entries.is_empty() {
            report.failed += entries.len();
            record_pending_script_attach_failures(
                &mut report,
                &entries,
                "managed scripting runtime is unavailable",
            );
            tracing::error!(
                "cannot attach {} authored scripts because the managed scripting runtime is unavailable",
                entries.len()
            );
        }
        return report;
    };

    let buffer = encode_pending_managed_script_entries(&entries);
    if buffer.len() > i32::MAX as usize {
        tracing::error!(
            "managed script attach buffer is too large: {} bytes",
            buffer.len()
        );
        report.failed += entries.len();
        record_pending_script_attach_failures(
            &mut report,
            &entries,
            "managed script attach buffer is too large",
        );
        return report;
    }

    let mut out_ptr: *mut u8 = std::ptr::null_mut();
    let mut out_len = 0i32;
    let mut attached = 0usize;
    let mut failed = 0usize;
    {
        let Some(_world_guard) =
            acacia_scripting::ffi::world_ptr::enter_world_ptr(world as *mut acacia_ecs::World)
        else {
            tracing::error!("failed to enter world pointer while attaching managed scripts");
            report.failed += entries.len().max(usize::from(entries.is_empty()));
            if entries.is_empty() {
                report.failed_details.push(
                    "failed to enter world pointer while finalizing pending scripts".to_owned(),
                );
            } else {
                record_pending_script_attach_failures(
                    &mut report,
                    &entries,
                    "failed to enter world pointer",
                );
            }
            return report;
        };

        let finalized = consume_pending_script_records(world, &skipped);
        collect_finalized_script_references(world, finalized, &mut report);
        if entries.is_empty() {
            return report;
        }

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
            record_pending_script_attach_failures(
                &mut report,
                &entries,
                "managed play enter failed",
            );
            return report;
        }
        if let Err(error) = validate_managed_play_response_shape(created, out_len, entries.len()) {
            tracing::error!(%error, "managed play enter returned an invalid response");
            report.failed += entries.len();
            record_pending_script_attach_failures(&mut report, &entries, &error);
            return report;
        }
        if out_ptr.is_null() {
            let error = "managed play enter returned a null response pointer";
            tracing::error!(error, "managed play enter returned an invalid response");
            report.failed += entries.len();
            record_pending_script_attach_failures(&mut report, &entries, error);
            return report;
        }

        let response =
            unsafe { std::slice::from_raw_parts_mut(out_ptr.cast::<u8>(), out_len as usize) };
        let mut pending = pending_script_attach_keys(&entries);
        let response_validation = world
            .get_resource::<acacia_scripting_core::ScriptTypeMap>()
            .ok_or_else(|| "no managed script type registry is loaded".to_string())
            .and_then(|script_types| {
                validate_managed_play_response_records(response, &pending, script_types)
            });
        if let Err(error) = response_validation {
            tracing::error!(%error, "managed play enter returned an invalid response");
            report.failed += entries.len();
            record_pending_script_attach_failures(&mut report, &entries, &error);
            return report;
        }

        let mut returned = Vec::new();
        for (record_index, chunk) in response
            .chunks_exact(MANAGED_PLAY_RESPONSE_RECORD_SIZE)
            .enumerate()
        {
            let entity_bits = u64::from_le_bytes(chunk[0..8].try_into().unwrap());
            let type_id = u64::from_le_bytes(chunk[8..16].try_into().unwrap());
            let gc_handle = u64::from_le_bytes(chunk[16..24].try_into().unwrap());
            let pending_key = take_pending_script_key(&mut pending, entity_bits, type_id);
            let script_name = pending_key
                .as_ref()
                .map(|key| key.script_name.clone())
                .unwrap_or_else(|| format!("script type {type_id:#x} on entity {entity_bits:#x}"));
            let Some(pending_key) = pending_key else {
                failed += 1;
                report.failed_details.push(format!(
                    "{script_name}: managed play enter returned an unrequested instance"
                ));
                continue;
            };
            returned.push((
                record_index,
                pending_key,
                acacia_scripting::types::FfiEntity(entity_bits),
                acacia_scripting::types::FfiScriptTypeId(type_id),
                acacia_scripting::types::FfiGCHandle(gc_handle),
            ));
        }
        for PendingScriptAttachKey {
            entity_bits,
            script_name,
            ..
        } in pending
        {
            failed += 1;
            report.failed_details.push(format!(
                "{script_name} on entity {entity_bits:#x}: managed play enter did not return an instance"
            ));
        }
        let requests = returned
            .iter()
            .map(|(_, _, entity, type_id, gc_handle)| (*entity, *type_id, *gc_handle))
            .collect::<Vec<_>>();
        match unsafe {
            acacia_scripting::ffi::script::acacia_script_attach_batch_to_world(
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
                attached += returned.len();
                let finalized = consume_pending_script_records(world, &successful);
                collect_finalized_script_references(world, finalized, &mut report);
            }
            Err((failed_index, status)) => {
                let detail = acacia_last_error_detail();
                failed += returned.len();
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
    }

    report.attached = attached;
    report.failed += failed;
    if report.failed == 0 {
        tracing::info!(
            "attached {attached}/{} managed scripts from node data",
            report.attempted
        );
    } else {
        tracing::warn!(
            "attached {attached}/{} managed scripts from node data ({} failed)",
            report.attempted,
            report.failed
        );
    }
    report
}

pub(crate) fn script_type_id_from_name(name: &str) -> u64 {
    xxhash_rust::xxh64::xxh64(name.as_bytes(), 0)
}
