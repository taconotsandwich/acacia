use super::entries::{PendingManagedScriptEntry, PendingScriptRecordKey};
use super::{ManagedScriptAttachReport, script_type_id_from_name};

pub(super) const MANAGED_PLAY_RESPONSE_RECORD_SIZE: usize = 32;

/// Return a play-enter response to managed code. Releasing it can run managed
/// cancellation callbacks, so the call crosses out of the host borrow.
pub(super) fn free_managed_play_response(
    world: &mut acacia_ecs::World,
    free: acacia_script_cs::dispatch::ManagedPlayFreeFn,
    ptr: *mut u8,
) {
    if ptr.is_null() {
        return;
    }
    acacia_script_cs::ffi::world_ptr::cross_world(world, || {
        // SAFETY: `ptr` is the response the matching play-enter call returned,
        // and it is released exactly once here.
        unsafe { free(ptr) }
    });
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct PendingScriptAttachKey {
    pub(super) entity_bits: u64,
    pub(super) type_id: u64,
    pub(super) script_name: String,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) enum PendingScriptOmission {
    MissingFactory,
    RegisteredFactory,
    RegistryIdentityMismatch { registered_name: String },
}

impl PendingScriptAttachKey {
    pub(super) fn record_key(&self) -> PendingScriptRecordKey {
        PendingScriptRecordKey {
            entity_bits: self.entity_bits,
            script_name: self.script_name.clone(),
        }
    }
}

pub(super) fn pending_script_attach_keys(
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

pub(super) fn classify_pending_script_omission(
    request: &PendingScriptAttachKey,
    script_types: &acacia_scripting_core::ScriptTypeMap,
) -> PendingScriptOmission {
    match script_types.type_name(acacia_scripting_core::ScriptTypeId(request.type_id)) {
        None => PendingScriptOmission::MissingFactory,
        Some(registered_name) if registered_name == request.script_name => {
            PendingScriptOmission::RegisteredFactory
        }
        Some(registered_name) => PendingScriptOmission::RegistryIdentityMismatch {
            registered_name: registered_name.to_owned(),
        },
    }
}

/// Check a managed play-enter response against the batch it answers.
///
/// An empty response (`created == 0`, `response_len == 0`) is structurally
/// canonical, but its meaning is decided against the committed script registry:
/// only an unregistered request is a missing factory. Counts that disagree with
/// each other or overrun the request are malformed.
pub(super) fn validate_managed_play_response_shape(
    created: i32,
    response_len: i32,
    requested: usize,
) -> Result<usize, String> {
    if created < 0 {
        return Err(format!(
            "managed play enter returned negative created count {created}"
        ));
    }
    if response_len < 0 {
        return Err(format!(
            "managed play enter returned negative response length {response_len}"
        ));
    }

    let response_len = response_len as usize;
    if !response_len.is_multiple_of(MANAGED_PLAY_RESPONSE_RECORD_SIZE) {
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

pub(super) fn validate_managed_play_response_records(
    response: &[u8],
    requested: &[PendingScriptAttachKey],
    script_types: &acacia_scripting_core::ScriptTypeMap,
) -> Result<(), String> {
    if !response
        .len()
        .is_multiple_of(MANAGED_PLAY_RESPONSE_RECORD_SIZE)
    {
        return Err(format!(
            "managed play enter returned noncanonical response length {}",
            response.len()
        ));
    }

    let mut unmatched = requested.to_vec();
    let mut returned_handles = std::collections::HashSet::with_capacity(
        response.len() / MANAGED_PLAY_RESPONSE_RECORD_SIZE,
    );
    for chunk in response.as_chunks::<MANAGED_PLAY_RESPONSE_RECORD_SIZE>().0 {
        let entity_bits = u64::from_le_bytes(chunk[0..8].try_into().unwrap());
        let type_id = u64::from_le_bytes(chunk[8..16].try_into().unwrap());
        let Some(request) = take_pending_script_key(&mut unmatched, entity_bits, type_id) else {
            return Err(format!(
                "managed play enter returned an unrequested or duplicate instance for entity {entity_bits:#x} type {type_id:#x}"
            ));
        };
        let registered_name = script_types
            .type_name(acacia_scripting_core::ScriptTypeId(type_id))
            .ok_or_else(|| {
                format!(
                    "managed play enter returned unregistered script type {type_id:#x} for {} on entity {entity_bits:#x}",
                    request.script_name
                )
            })?;
        if registered_name != request.script_name {
            return Err(format!(
                "managed script registry maps type {type_id:#x} to {registered_name}, not {} requested on entity {entity_bits:#x}",
                request.script_name
            ));
        }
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
            .expect("registered script name must have callback metadata")
            .0;
        let returned_callback_mask = u16::from_le_bytes(chunk[24..26].try_into().unwrap());
        if returned_callback_mask != expected_callback_mask {
            return Err(format!(
                "managed play enter returned callback mask {returned_callback_mask:#04x} for {} on entity {entity_bits:#x}, expected {expected_callback_mask:#04x}",
                request.script_name
            ));
        }
        if chunk[26..MANAGED_PLAY_RESPONSE_RECORD_SIZE]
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

pub(super) fn record_pending_script_attach_failures(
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

pub(super) fn take_pending_script_key(
    pending: &mut Vec<PendingScriptAttachKey>,
    entity_bits: u64,
    type_id: u64,
) -> Option<PendingScriptAttachKey> {
    let index = pending
        .iter()
        .position(|entry| entry.entity_bits == entity_bits && entry.type_id == type_id)?;
    Some(pending.swap_remove(index))
}

pub(super) fn acacia_last_error_detail() -> String {
    let mut buffer = vec![0u8; 1024];
    // SAFETY: `acacia_get_last_error` requires `buf` to point to at least `buf_len` writable bytes.
    // `buffer` is a live, zero-initialized 1024-byte `Vec` owned by this frame, and its own length
    // (1024, which fits `i32`) is passed as `buf_len`.
    let len = unsafe {
        acacia_script_cs::acacia_get_last_error(buffer.as_mut_ptr(), buffer.len() as i32)
    };
    if len <= 1 {
        return String::new();
    }
    let len = (len as usize).saturating_sub(1).min(buffer.len());
    String::from_utf8_lossy(&buffer[..len]).into_owned()
}
