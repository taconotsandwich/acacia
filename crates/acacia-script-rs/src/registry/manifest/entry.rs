//! The manifest registration entry points: one ABI script record in, one
//! validated host-side entry out.

use alloc::borrow::ToOwned;
use alloc::string::String;
use alloc::vec::Vec;

use acacia_scripting_core::CallbackMask;

use crate::abi::{AccessList, CallbackThunk, ScriptRecord};
use crate::identity::ScriptName;
use crate::mask::Callback;
use crate::registry::{RegistryError, ScriptTypeEntry};

use super::decode::read_manifest_str;
use super::records::{decode_record_fields, read_layout_claims};

/// Canonical array index for a callback, matching [`Callback::ALL`] order.
pub(in crate::registry) const fn callback_index(cb: Callback) -> usize {
    match cb {
        Callback::Awake => 0,
        Callback::OnEnable => 1,
        Callback::Start => 2,
        Callback::Update => 3,
        Callback::FixedUpdate => 4,
        Callback::LateUpdate => 5,
        Callback::OnDisable => 6,
        Callback::OnDestroy => 7,
        Callback::OnApplicationQuit => 8,
        Callback::OnApplicationFocusGained => 9,
        Callback::OnApplicationFocusLost => 10,
    }
}

/// The record's thunk slot for `cb`.
fn record_slot(record: &ScriptRecord, cb: Callback) -> Option<CallbackThunk> {
    match cb {
        Callback::Awake => record.awake,
        Callback::OnEnable => record.on_enable,
        Callback::Start => record.start,
        Callback::Update => record.update,
        Callback::FixedUpdate => record.fixed_update,
        Callback::LateUpdate => record.late_update,
        Callback::OnDisable => record.on_disable,
        Callback::OnDestroy => record.on_destroy,
        Callback::OnApplicationQuit => record.on_application_quit,
        Callback::OnApplicationFocusGained => record.on_application_focus_gained,
        Callback::OnApplicationFocusLost => record.on_application_focus_lost,
    }
}

/// Validate one record and build its safe host-side entry.
///
/// # Safety
///
/// `record`'s name and access-name pointers must reference valid UTF-8 bytes for
/// their stated lengths (per
/// [`crate::registry::NativeScriptRegistry::register_manifest`]).
pub(in crate::registry) unsafe fn build_entry(
    record: &ScriptRecord,
) -> Result<ScriptTypeEntry, RegistryError> {
    // SAFETY: caller guarantees name_ptr/name_len describe valid bytes.
    let name_str =
        unsafe { read_manifest_str(record.name_ptr, record.name_len) }.ok_or_else(|| {
            RegistryError::MalformedManifest {
                reason: "script name pointer is null or not valid UTF-8".to_owned(),
            }
        })?;
    let name = ScriptName::parse(&name_str).map_err(|source| RegistryError::InvalidName {
        raw: name_str.clone(),
        source,
    })?;

    // Mask must agree with the null-ness of every thunk slot, both directions.
    let mask = CallbackMask(record.callback_mask);
    let mut callbacks: [Option<CallbackThunk>; 11] = [None; 11];
    for cb in Callback::ALL {
        let mask_declares = mask.has(cb.mask_bit());
        let slot = record_slot(record, cb);
        let thunk_present = slot.is_some();
        if mask_declares != thunk_present {
            return Err(RegistryError::MaskThunkMismatch {
                script: name.as_str().to_owned(),
                callback: cb,
                mask_declares,
                thunk_present,
            });
        }
        callbacks[callback_index(cb)] = slot;
    }

    // SAFETY: caller guarantees each access list's names/len describe valid
    // bytes; each helper checks its own count/null invariants.
    let component_reads = unsafe { read_access_list(&record.component_reads) }?;
    let component_writes = unsafe { read_access_list(&record.component_writes) }?;
    let resource_reads = unsafe { read_access_list(&record.resource_reads) }?;
    let resource_writes = unsafe { read_access_list(&record.resource_writes) }?;
    let event_reads = unsafe { read_access_list(&record.event_reads) }?;

    // SAFETY: caller guarantees the field-metadata array describes valid entries
    // for its stated length; the helper checks count/null invariants and kinds.
    let fields = unsafe {
        decode_record_fields(
            record.fields,
            record.field_count,
            record.field_defaults,
            record.field_defaults_len,
            "script",
            name.as_str(),
        )
    }?;

    // SAFETY: caller guarantees the layout-claim array describes valid entries
    // for its stated length with valid UTF-8 name spans.
    let layout_claims = unsafe {
        read_layout_claims(
            record,
            name.as_str(),
            [
                &component_reads,
                &component_writes,
                &resource_reads,
                &resource_writes,
                &event_reads,
            ],
        )
    }?;

    let type_id = name.type_id();
    Ok(ScriptTypeEntry {
        name,
        type_id,
        callback_mask: mask,
        execution_order: record.execution_order,
        size: record.size,
        align: record.align,
        construct: record.construct,
        drop_in_place: record.drop_in_place,
        clone: record.clone,
        deserialize: record.deserialize,
        callbacks,
        component_reads,
        component_writes,
        resource_reads,
        resource_writes,
        event_reads,
        fields,
        layout_claims,
        component_type_id: None,
        resolved_access: None,
    })
}

/// Read a declared-access list into an owned `Vec<String>`.
///
/// # Safety
///
/// `list.names` must point to `list.count` valid [`crate::abi::AccessName`]s
/// whose byte spans are valid UTF-8.
unsafe fn read_access_list(list: &AccessList) -> Result<Vec<String>, RegistryError> {
    if list.count == 0 {
        return Ok(Vec::new());
    }
    if list.names.is_null() {
        return Err(RegistryError::MalformedManifest {
            reason: "access list count > 0 but names pointer is null".to_owned(),
        });
    }
    // SAFETY: caller guarantees `names` points to `count` valid AccessNames.
    let names = unsafe { core::slice::from_raw_parts(list.names, list.count) };
    let mut out = Vec::with_capacity(names.len());
    for entry in names {
        // SAFETY: each AccessName's ptr/len describes valid bytes per contract.
        let name = unsafe { read_manifest_str(entry.ptr, entry.len) }.ok_or_else(|| {
            RegistryError::MalformedManifest {
                reason: "declared-access name is null or not valid UTF-8".to_owned(),
            }
        })?;
        out.push(name);
    }
    Ok(out)
}
