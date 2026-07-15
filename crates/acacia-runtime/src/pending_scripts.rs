#[derive(Debug)]
struct PendingManagedScriptEntry {
    entity_bits: u64,
    script_name: String,
    field_toml: Vec<u8>,
}

#[derive(Debug)]
struct PendingScriptNameCollision {
    entity_bits: u64,
    canonical_name: String,
    authored_names: Vec<String>,
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct PendingScriptRecordKey {
    entity_bits: u64,
    script_name: String,
}

struct ManagedPlayResponseGuard {
    ptr: *mut u8,
    free: acacia_scripting::dispatch::ManagedPlayFreeFn,
}

const MANAGED_PLAY_RESPONSE_RECORD_SIZE: usize = 32;

impl ManagedPlayResponseGuard {
    fn new(ptr: *mut u8, free: acacia_scripting::dispatch::ManagedPlayFreeFn) -> Self {
        Self { ptr, free }
    }
}

impl Drop for ManagedPlayResponseGuard {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe { (self.free)(self.ptr) };
            self.ptr = std::ptr::null_mut();
        }
    }
}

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
/// script) get their authored scripts too; Awake/Start then fire on the next
/// script dispatch.
pub(crate) fn attach_pending_managed_scripts(world: &mut acacia_ecs::World) {
    let _ = attach_pending_managed_scripts_report(world);
}

pub(crate) fn attach_pending_managed_scripts_report(
    world: &mut acacia_ecs::World,
) -> ManagedScriptAttachReport {
    let Some(play) = world
        .get_resource::<acacia_scripting::dispatch::ManagedPlayDispatcher>()
        .copied()
    else {
        return ManagedScriptAttachReport::default();
    };

    let name_collisions = canonicalize_pending_script_names(world);
    let (entries, skipped) = collect_pending_managed_script_entries(world, &name_collisions);
    if entries.is_empty() && name_collisions.is_empty() && skipped.is_empty() {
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
    let failed_details = name_collisions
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
        .collect();
    let mut report = ManagedScriptAttachReport {
        attempted: entries.len() + name_collision_count,
        attached: 0,
        failed: name_collision_count,
        attempted_names,
        failed_details,
    };

    if entries.is_empty() && skipped.is_empty() {
        return report;
    }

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
    let mut out_len: i32 = 0;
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

        let mut successful = Vec::new();
        for chunk in response.chunks_exact_mut(MANAGED_PLAY_RESPONSE_RECORD_SIZE) {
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
            let status = unsafe {
                acacia_scripting::ffi::script::acacia_script_attach_to_world(
                    world as *mut acacia_ecs::World,
                    acacia_scripting::types::FfiEntity(entity_bits),
                    acacia_scripting::types::FfiScriptTypeId(type_id),
                    acacia_scripting::types::FfiGCHandle(gc_handle),
                )
            };
            if status == acacia_scripting::StatusCode::Ok {
                chunk[16..24].fill(0);
                attached += 1;
                successful.push(pending_key.record_key());
            } else {
                failed += 1;
                let detail = acacia_last_error_detail();
                if detail.is_empty() {
                    report.failed_details.push(format!(
                        "{script_name} on entity {entity_bits:#x}: {status:?}"
                    ));
                } else {
                    report.failed_details.push(format!(
                        "{script_name} on entity {entity_bits:#x}: {status:?}: {detail}"
                    ));
                }
                tracing::warn!(
                    "failed to attach managed script {script_name} entity={entity_bits:#x} \
                     type={type_id:#x}: {:?}: {}",
                    status,
                    detail
                );
            }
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
        let finalized = consume_pending_script_records(world, &successful);
        collect_finalized_script_references(world, finalized, &mut report);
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

fn canonicalize_pending_script_names(
    world: &mut acacia_ecs::World,
) -> Vec<PendingScriptNameCollision> {
    let component_id =
        acacia_core::ComponentTypeId::of::<acacia_scripting_core::PendingScriptFields>();
    let updates = {
        let Some(field_map) =
            world.get_resource::<acacia_scripting_core::field_map::FieldMapResource>()
        else {
            return Vec::new();
        };
        world
            .iter_component_by_id(component_id)
            .map(|(entity, ptr)| {
                let pending =
                    unsafe { &*(ptr as *const acacia_scripting_core::PendingScriptFields) };
                let entity_bits = (entity.generation() as u64) << 32 | u64::from(entity.index());
                let (normalized, collisions) =
                    canonicalize_pending_script_component(pending, field_map, entity_bits);
                (entity, normalized, collisions)
            })
            .collect::<Vec<_>>()
    };

    let mut collisions = Vec::new();
    for (entity, normalized, entity_collisions) in updates {
        if let Some(pending) =
            world.get_component_mut::<acacia_scripting_core::PendingScriptFields>(entity)
        {
            *pending = normalized;
        }
        collisions.extend(entity_collisions);
    }
    collisions.sort_unstable_by(|left, right| {
        left.entity_bits
            .cmp(&right.entity_bits)
            .then_with(|| left.canonical_name.cmp(&right.canonical_name))
    });
    for collision in &collisions {
        tracing::warn!(
            "rejecting managed scripts [{}] on entity {:#x}: all resolve to canonical name {}",
            collision.authored_names.join(", "),
            collision.entity_bits,
            collision.canonical_name
        );
    }
    collisions
}

fn canonicalize_pending_script_component(
    pending: &acacia_scripting_core::PendingScriptFields,
    field_map: &acacia_scripting_core::field_map::FieldMapResource,
    entity_bits: u64,
) -> (
    acacia_scripting_core::PendingScriptFields,
    Vec<PendingScriptNameCollision>,
) {
    let mut grouped = std::collections::BTreeMap::<
        String,
        Vec<(
            String,
            Vec<u8>,
            acacia_scripting_core::PendingScriptFieldOrigin,
            bool,
        )>,
    >::new();
    for (authored_name, bytes) in &pending.scripts {
        let canonical_name = field_map
            .canonical_name_for_authored(authored_name)
            .unwrap_or(authored_name)
            .to_owned();
        let origin = pending
            .origin(authored_name)
            .unwrap_or(acacia_scripting_core::PendingScriptFieldOrigin::AuthoredToml);
        let enabled = pending.is_enabled(authored_name).unwrap_or(true);
        grouped.entry(canonical_name).or_default().push((
            authored_name.clone(),
            bytes.clone(),
            origin,
            enabled,
        ));
    }

    let mut normalized = acacia_scripting_core::PendingScriptFields::default();
    let mut collisions = Vec::new();
    for (canonical_name, mut scripts) in grouped {
        scripts.sort_unstable_by(|left, right| left.0.cmp(&right.0));
        if scripts.len() > 1 {
            let authored_names = scripts
                .iter()
                .map(|(name, _, _, _)| name.clone())
                .collect::<Vec<_>>();
            for (authored_name, bytes, origin, enabled) in scripts {
                match origin {
                    acacia_scripting_core::PendingScriptFieldOrigin::AuthoredToml => {
                        normalized.insert_authored_with_enabled(authored_name, bytes, enabled);
                    }
                    acacia_scripting_core::PendingScriptFieldOrigin::MaterializedBlob => {
                        normalized.insert_materialized_with_enabled(authored_name, bytes, enabled);
                    }
                    acacia_scripting_core::PendingScriptFieldOrigin::ExistingNativeStorage => {
                        normalized.insert_existing_native(authored_name.clone());
                        normalized.set_enabled(&authored_name, enabled);
                    }
                }
            }
            collisions.push(PendingScriptNameCollision {
                entity_bits,
                canonical_name,
                authored_names,
            });
            continue;
        }
        let (authored_name, bytes, origin, enabled) = scripts.pop().unwrap();
        debug_assert_eq!(
            field_map
                .canonical_name_for_authored(&authored_name)
                .unwrap_or(&authored_name),
            canonical_name
        );
        match origin {
            acacia_scripting_core::PendingScriptFieldOrigin::AuthoredToml => {
                normalized.insert_authored_with_enabled(canonical_name, bytes, enabled);
            }
            acacia_scripting_core::PendingScriptFieldOrigin::MaterializedBlob => {
                normalized.insert_materialized_with_enabled(canonical_name, bytes, enabled);
            }
            acacia_scripting_core::PendingScriptFieldOrigin::ExistingNativeStorage => {
                normalized.insert_existing_native(canonical_name.clone());
                normalized.set_enabled(&canonical_name, enabled);
            }
        }
    }
    (normalized, collisions)
}

fn collect_pending_managed_script_entries(
    world: &acacia_ecs::World,
    collisions: &[PendingScriptNameCollision],
) -> (Vec<PendingManagedScriptEntry>, Vec<PendingScriptRecordKey>) {
    let type_id = acacia_core::ComponentTypeId::of::<acacia_scripting_core::PendingScriptFields>();
    let mut entries = Vec::new();
    let mut skipped = Vec::new();

    for (entity, ptr) in world.iter_component_by_id(type_id) {
        let pending = unsafe { &*(ptr as *const acacia_scripting_core::PendingScriptFields) };
        let entity_bits = (entity.generation() as u64) << 32 | entity.index() as u64;
        for (script_name, field_toml) in &pending.scripts {
            if collisions.iter().any(|collision| {
                collision.entity_bits == entity_bits
                    && collision
                        .authored_names
                        .iter()
                        .any(|name| name == script_name)
            }) {
                continue;
            }
            let field_toml = normalized_pending_script_toml(script_name, field_toml);
            let Some(field_toml) = field_toml else {
                skipped.push(PendingScriptRecordKey {
                    entity_bits,
                    script_name: script_name.clone(),
                });
                continue;
            };
            entries.push(PendingManagedScriptEntry {
                entity_bits,
                script_name: script_name.clone(),
                field_toml,
            });
        }
    }

    entries.sort_by(|a, b| {
        a.entity_bits
            .cmp(&b.entity_bits)
            .then_with(|| a.script_name.cmp(&b.script_name))
    });
    skipped.sort_unstable_by(|left, right| {
        left.entity_bits
            .cmp(&right.entity_bits)
            .then_with(|| left.script_name.cmp(&right.script_name))
    });
    (entries, skipped)
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct PendingScriptAttachKey {
    entity_bits: u64,
    type_id: u64,
    script_name: String,
}

impl PendingScriptAttachKey {
    fn record_key(&self) -> PendingScriptRecordKey {
        PendingScriptRecordKey {
            entity_bits: self.entity_bits,
            script_name: self.script_name.clone(),
        }
    }
}

fn pending_script_attach_keys(
    entries: &[PendingManagedScriptEntry],
) -> Vec<PendingScriptAttachKey> {
    entries
        .iter()
        .map(|entry| PendingScriptAttachKey {
            entity_bits: entry.entity_bits,
            type_id: script_type_id_from_name(&entry.script_name),
            script_name: entry.script_name.clone(),
        })
        .collect()
}

fn validate_managed_play_response_shape(
    created: i32,
    response_len: i32,
    requested: usize,
) -> Result<usize, String> {
    if created <= 0 {
        return Err(format!(
            "managed play enter returned non-positive created count {created}"
        ));
    }
    if response_len <= 0 {
        return Err(format!(
            "managed play enter returned non-positive response length {response_len}"
        ));
    }

    let response_len = response_len as usize;
    if response_len % MANAGED_PLAY_RESPONSE_RECORD_SIZE != 0 {
        return Err(format!(
            "managed play enter returned noncanonical response length {response_len}"
        ));
    }

    let record_count = response_len / MANAGED_PLAY_RESPONSE_RECORD_SIZE;
    if created as usize != record_count {
        return Err(format!(
            "managed play enter created count {created} does not match response record count {record_count}"
        ));
    }
    if record_count > requested {
        return Err(format!(
            "managed play enter returned {record_count} instances for {requested} requests"
        ));
    }

    Ok(record_count)
}

fn validate_managed_play_response_records(
    response: &[u8],
    requested: &[PendingScriptAttachKey],
    script_types: &acacia_scripting_core::ScriptTypeMap,
) -> Result<(), String> {
    if response.len() % MANAGED_PLAY_RESPONSE_RECORD_SIZE != 0 {
        return Err(format!(
            "managed play enter returned noncanonical response length {}",
            response.len()
        ));
    }

    let mut unmatched = requested.to_vec();
    let mut returned_handles = std::collections::HashSet::with_capacity(
        response.len() / MANAGED_PLAY_RESPONSE_RECORD_SIZE,
    );
    for chunk in response.chunks_exact(MANAGED_PLAY_RESPONSE_RECORD_SIZE) {
        let entity_bits = u64::from_le_bytes(chunk[0..8].try_into().unwrap());
        let type_id = u64::from_le_bytes(chunk[8..16].try_into().unwrap());
        let Some(request) = take_pending_script_key(&mut unmatched, entity_bits, type_id) else {
            return Err(format!(
                "managed play enter returned an unrequested or duplicate instance for entity {entity_bits:#x} type {type_id:#x}"
            ));
        };
        let gc_handle = u64::from_le_bytes(chunk[16..24].try_into().unwrap());
        if gc_handle == 0 {
            return Err(format!(
                "managed play enter returned a zero GC handle for {} on entity {entity_bits:#x}",
                request.script_name
            ));
        }
        if !returned_handles.insert(gc_handle) {
            return Err(format!(
                "managed play enter returned duplicate GC handle {gc_handle:#x} for {} on entity {entity_bits:#x}",
                request.script_name
            ));
        }
        let expected_callback_mask = script_types
            .callback_mask(acacia_scripting_core::ScriptTypeId(type_id))
            .ok_or_else(|| {
                format!(
                    "managed play enter returned unregistered script type {type_id:#x} for {} on entity {entity_bits:#x}",
                    request.script_name
                )
            })?
            .0;
        let returned_callback_mask = chunk[24];
        if returned_callback_mask != expected_callback_mask {
            return Err(format!(
                "managed play enter returned callback mask {returned_callback_mask:#04x} for {} on entity {entity_bits:#x}, expected {expected_callback_mask:#04x}",
                request.script_name
            ));
        }
        if chunk[25..MANAGED_PLAY_RESPONSE_RECORD_SIZE]
            .iter()
            .any(|byte| *byte != 0)
        {
            return Err(format!(
                "managed play enter returned nonzero reserved bytes for {} on entity {entity_bits:#x}",
                request.script_name
            ));
        }
    }

    Ok(())
}

fn record_pending_script_attach_failures(
    report: &mut ManagedScriptAttachReport,
    entries: &[PendingManagedScriptEntry],
    reason: &str,
) {
    report.failed_details.extend(entries.iter().map(|entry| {
        format!(
            "{} on entity {:#x}: {reason}",
            entry.script_name, entry.entity_bits
        )
    }));
}

fn take_pending_script_key(
    pending: &mut Vec<PendingScriptAttachKey>,
    entity_bits: u64,
    type_id: u64,
) -> Option<PendingScriptAttachKey> {
    let index = pending
        .iter()
        .position(|entry| entry.entity_bits == entity_bits && entry.type_id == type_id)?;
    Some(pending.swap_remove(index))
}

fn consume_pending_script_records(
    world: &mut acacia_ecs::World,
    records: &[PendingScriptRecordKey],
) -> Vec<acacia_core::Entity> {
    let mut grouped = std::collections::BTreeMap::<u64, Vec<&str>>::new();
    for record in records {
        grouped
            .entry(record.entity_bits)
            .or_default()
            .push(&record.script_name);
    }

    let mut finalized = Vec::new();
    for (entity_bits, names) in grouped {
        let entity = acacia_core::Entity::from(acacia_scripting_core::FfiEntity(entity_bits));
        if !world.is_alive(entity) {
            continue;
        }
        let remove_component = world
            .get_component_mut::<acacia_scripting_core::PendingScriptFields>(entity)
            .is_some_and(|pending| {
                for name in names {
                    pending.remove(name);
                }
                pending.is_empty()
            });
        if remove_component
            && world.remove_component::<acacia_scripting_core::PendingScriptFields>(entity)
        {
            finalized.push(entity);
        }
    }
    finalized
}

fn collect_finalized_script_references(
    world: &mut acacia_ecs::World,
    entities: Vec<acacia_core::Entity>,
    report: &mut ManagedScriptAttachReport,
) {
    for entity in entities {
        if let Err(error) =
            acacia_scripting::ffi::script::collect_deferred_script_references_from_world(
                world, entity,
            )
        {
            let entity_bits = (u64::from(entity.generation()) << 32) | u64::from(entity.index());
            report.failed += 1;
            report.failed_details.push(format!(
                "deferred reference collection on entity {entity_bits:#x}: {error}"
            ));
        }
    }
}

pub(crate) fn script_type_id_from_name(name: &str) -> u64 {
    xxhash_rust::xxh64::xxh64(name.as_bytes(), 0)
}

fn acacia_last_error_detail() -> String {
    let mut buffer = vec![0u8; 1024];
    let len = unsafe {
        acacia_scripting::acacia_get_last_error(buffer.as_mut_ptr(), buffer.len() as i32)
    };
    if len <= 1 {
        return String::new();
    }
    let len = (len as usize).saturating_sub(1).min(buffer.len());
    String::from_utf8_lossy(&buffer[..len]).into_owned()
}

fn normalized_pending_script_toml(script_name: &str, field_toml: &[u8]) -> Option<Vec<u8>> {
    let Ok(toml_text) = std::str::from_utf8(field_toml) else {
        return Some(field_toml.to_vec());
    };
    let Ok(mut fields) = toml_text.parse::<toml::Table>() else {
        return Some(field_toml.to_vec());
    };
    fields.remove(acacia_node::SCRIPT_METADATA_TABLE);
    match toml::to_string(&fields) {
        Ok(text) => Some(text.into_bytes()),
        Err(err) => {
            tracing::warn!("failed to normalize script fields for {script_name}: {err}");
            Some(field_toml.to_vec())
        }
    }
}

fn encode_pending_managed_script_entries(entries: &[PendingManagedScriptEntry]) -> Vec<u8> {
    let mut buffer = Vec::new();
    for entry in entries {
        let name_bytes = entry.script_name.as_bytes();
        if name_bytes.len() > u16::MAX as usize {
            tracing::warn!(
                "skipping managed script with overlong type name: {}",
                entry.script_name
            );
            continue;
        }
        if entry.field_toml.len() > u32::MAX as usize {
            tracing::warn!(
                "skipping managed script {} because field data is too large",
                entry.script_name
            );
            continue;
        }

        buffer.extend_from_slice(&entry.entity_bits.to_le_bytes());
        buffer.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        buffer.extend_from_slice(name_bytes);
        buffer.extend_from_slice(&(entry.field_toml.len() as u32).to_le_bytes());
        buffer.extend_from_slice(&entry.field_toml);
    }
    buffer
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_scripting_core::field_map::{
        seal_script_layout_fingerprint, FieldBlobEntry, FieldMapResource,
    };
    use acacia_scripting_core::script_host::{CallbackMask, ScriptTypeId};
    use acacia_scripting_core::{PendingScriptFields, ScriptTypeMap};

    #[test]
    fn managed_play_response_shape_rejects_noncanonical_lengths() {
        let error = validate_managed_play_response_shape(1, 31, 1)
            .expect_err("partial records must be rejected");
        assert!(error.contains("noncanonical response length 31"));

        let error = validate_managed_play_response_shape(1, 33, 1)
            .expect_err("trailing response bytes must be rejected");
        assert!(error.contains("noncanonical response length 33"));
    }

    #[test]
    fn managed_play_response_shape_rejects_count_mismatches() {
        let error = validate_managed_play_response_shape(2, 32, 2)
            .expect_err("created count must equal record count");
        assert!(error.contains("does not match response record count 1"));

        let error = validate_managed_play_response_shape(2, 64, 1)
            .expect_err("responses cannot exceed requests");
        assert!(error.contains("returned 2 instances for 1 requests"));
    }

    #[test]
    fn managed_play_response_records_reject_mask_and_reserved_byte_changes() {
        let script_name = "Game.Script";
        let type_id = script_type_id_from_name(script_name);
        let entity_bits = 0x1000_0002a;
        let callback_mask = CallbackMask(CallbackMask::CB_AWAKE | CallbackMask::CB_UPDATE);
        let mut script_types = ScriptTypeMap::new();
        script_types.register(
            ScriptTypeId(type_id),
            script_name.to_string(),
            0x889b_f4eb_3dbf_c7f3,
            callback_mask,
        );
        let requested = [PendingScriptAttachKey {
            entity_bits,
            type_id,
            script_name: script_name.to_string(),
        }];
        let mut response = [0u8; MANAGED_PLAY_RESPONSE_RECORD_SIZE];
        response[0..8].copy_from_slice(&entity_bits.to_le_bytes());
        response[8..16].copy_from_slice(&type_id.to_le_bytes());
        response[16..24].copy_from_slice(&41u64.to_le_bytes());
        response[24] = callback_mask.0;

        validate_managed_play_response_records(&response, &requested, &script_types)
            .expect("canonical response record");

        response[24] ^= CallbackMask::CB_START;
        let error = validate_managed_play_response_records(&response, &requested, &script_types)
            .expect_err("callback mask changes must reject the full response");
        assert!(error.contains("returned callback mask"));

        response[24] = callback_mask.0;
        response[31] = 1;
        let error = validate_managed_play_response_records(&response, &requested, &script_types)
            .expect_err("reserved bytes must remain zero");
        assert!(error.contains("nonzero reserved bytes"));
    }

    #[test]
    fn managed_play_response_records_reject_zero_and_duplicate_handles() {
        let script_name = "Game.Script";
        let type_id = script_type_id_from_name(script_name);
        let first_entity = 0x1000_0002a;
        let second_entity = 0x1000_0002b;
        let mut script_types = ScriptTypeMap::new();
        script_types.register(
            ScriptTypeId(type_id),
            script_name.to_string(),
            0x889b_f4eb_3dbf_c7f3,
            CallbackMask::NONE,
        );
        let requested = [
            PendingScriptAttachKey {
                entity_bits: first_entity,
                type_id,
                script_name: script_name.to_string(),
            },
            PendingScriptAttachKey {
                entity_bits: second_entity,
                type_id,
                script_name: script_name.to_string(),
            },
        ];
        let mut response = [0u8; MANAGED_PLAY_RESPONSE_RECORD_SIZE * 2];
        for (chunk, entity_bits) in response
            .chunks_exact_mut(MANAGED_PLAY_RESPONSE_RECORD_SIZE)
            .zip([first_entity, second_entity])
        {
            chunk[0..8].copy_from_slice(&entity_bits.to_le_bytes());
            chunk[8..16].copy_from_slice(&type_id.to_le_bytes());
        }

        let error = validate_managed_play_response_records(&response, &requested, &script_types)
            .expect_err("zero handles must reject the full response");
        assert!(error.contains("zero GC handle"));

        for chunk in response.chunks_exact_mut(MANAGED_PLAY_RESPONSE_RECORD_SIZE) {
            chunk[16..24].copy_from_slice(&41u64.to_le_bytes());
        }
        let error = validate_managed_play_response_records(&response, &requested, &script_types)
            .expect_err("duplicate handles must reject the full response");
        assert!(error.contains("duplicate GC handle 0x29"));
    }

    #[test]
    fn pending_name_canonicalization_preserves_disabled_state() {
        let type_id = script_type_id_from_name("Game.DisabledScript");
        let entry = seal_script_layout_fingerprint(FieldBlobEntry {
            type_id,
            layout_fingerprint: 0,
            type_aliases: vec![],
            blob_size: 0,
            blob_alignment: 1,
            fields: vec![],
            dynamic_fields: vec![],
            default_blob: vec![],
            dynamic_defaults: vec![],
        })
        .unwrap();
        let mut field_map = FieldMapResource::from_entries(vec![entry]);
        field_map.register_name("Game.DisabledScript".to_string(), type_id);
        let mut pending = PendingScriptFields::default();
        pending.insert_authored_with_enabled(
            "Game.DisabledScript".to_string(),
            b"Speed = 1.0\n".to_vec(),
            false,
        );

        let (normalized, collisions) =
            canonicalize_pending_script_component(&pending, &field_map, 41);

        assert!(collisions.is_empty());
        assert_eq!(normalized.is_enabled("Game.DisabledScript"), Some(false));
    }
}
