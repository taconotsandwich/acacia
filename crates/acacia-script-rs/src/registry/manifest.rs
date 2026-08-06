//! Validation and ownership conversion for plugin-provided script manifests.

use std::collections::HashSet;

use acacia_scripting_core::CallbackMask;

use crate::abi::{
    AccessList, CallbackThunk, FieldKind, FieldMeta, ScriptRecord, FIELD_FLAGS_KNOWN,
    FIELD_FLAG_LIST,
};
use crate::identity::ScriptName;
use crate::mask::Callback;

use super::{RegistryError, ScriptFieldInfo, ScriptTypeEntry};

/// Canonical array index for a callback, matching [`Callback::ALL`] order.
pub(super) const fn callback_index(cb: Callback) -> usize {
    match cb {
        Callback::Awake => 0,
        Callback::OnEnable => 1,
        Callback::Start => 2,
        Callback::Update => 3,
        Callback::FixedUpdate => 4,
        Callback::LateUpdate => 5,
        Callback::OnDisable => 6,
        Callback::OnDestroy => 7,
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
    }
}

/// Validate one record and build its safe host-side entry.
///
/// # Safety
///
/// `record`'s name and access-name pointers must reference valid UTF-8 bytes for
/// their stated lengths (per
/// [`super::NativeScriptRegistry::register_manifest`]).
pub(super) unsafe fn build_entry(record: &ScriptRecord) -> Result<ScriptTypeEntry, RegistryError> {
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
    let mut callbacks: [Option<CallbackThunk>; 8] = [None; 8];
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
    let fields = unsafe { read_field_metas(record, name.as_str()) }?;

    let type_id = name.type_id();
    Ok(ScriptTypeEntry {
        name,
        type_id,
        callback_mask: mask,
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
        component_type_id: None,
        resolved_access: None,
    })
}

/// Read a record's authored-field metadata into owned [`ScriptFieldInfo`]s,
/// validating every [`FieldKind`] discriminant.
///
/// # Safety
///
/// `record.fields` must point to `record.field_count` valid [`FieldMeta`]s whose
/// name spans are valid UTF-8 (per
/// [`super::NativeScriptRegistry::register_manifest`]).
unsafe fn read_field_metas(
    record: &ScriptRecord,
    script: &str,
) -> Result<Vec<ScriptFieldInfo>, RegistryError> {
    if record.field_count == 0 {
        return Ok(Vec::new());
    }
    if record.fields.is_null() {
        return Err(RegistryError::MalformedManifest {
            reason: format!("script `{script}` field_count > 0 but fields pointer is null"),
        });
    }
    // SAFETY: caller guarantees `fields` points to `field_count` valid FieldMetas.
    let metas: &[FieldMeta] =
        unsafe { std::slice::from_raw_parts(record.fields, record.field_count) };
    let mut out = Vec::with_capacity(metas.len());
    let mut names = HashSet::with_capacity(metas.len());
    for meta in metas {
        // SAFETY: each FieldMeta's name span is valid UTF-8 per contract.
        let name = unsafe { read_manifest_str(meta.name_ptr, meta.name_len) }.ok_or_else(|| {
            RegistryError::MalformedManifest {
                reason: format!("script `{script}` field name is null or not valid UTF-8"),
            }
        })?;
        if name.is_empty() {
            return Err(RegistryError::MalformedManifest {
                reason: format!("script `{script}` has an empty authored field name"),
            });
        }
        if name == "__acacia" {
            return Err(RegistryError::MalformedManifest {
                reason: format!(
                    "script `{script}` field `{name}` uses the reserved script metadata name"
                ),
            });
        }
        if !names.insert(name.clone()) {
            return Err(RegistryError::MalformedManifest {
                reason: format!(
                    "script `{script}` declares authored field `{name}` more than once"
                ),
            });
        }
        let kind =
            FieldKind::from_u32(meta.kind).ok_or_else(|| RegistryError::MalformedManifest {
                reason: format!(
                    "script `{script}` field `{name}` has unknown field kind {}",
                    meta.kind
                ),
            })?;
        // Refuse a flag this revision does not define rather than ignoring it: a
        // plugin that sets one means something by it, and quietly dropping the
        // meaning is how a field silently loses its arity.
        let unknown = meta.flags & !FIELD_FLAGS_KNOWN;
        if unknown != 0 {
            return Err(RegistryError::MalformedManifest {
                reason: format!(
                    "script `{script}` field `{name}` has unknown field flags {unknown:#x}"
                ),
            });
        }
        let list = meta.flags & FIELD_FLAG_LIST != 0;
        out.push(ScriptFieldInfo { name, kind, list });
    }
    Ok(out)
}

/// Copy a `(ptr, len)` UTF-8 span into an owned `String`. `len == 0` yields the
/// empty string. Returns `None` for a null pointer (with `len > 0`) or invalid
/// UTF-8.
///
/// # Safety
///
/// When `len > 0`, `ptr` must point to `len` readable bytes.
unsafe fn read_manifest_str(ptr: *const u8, len: usize) -> Option<String> {
    if len == 0 {
        return Some(String::new());
    }
    if ptr.is_null() {
        return None;
    }
    // SAFETY: caller guarantees `ptr` is valid for `len` bytes.
    let bytes = unsafe { std::slice::from_raw_parts(ptr, len) };
    std::str::from_utf8(bytes).ok().map(|s| s.to_owned())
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
    let names = unsafe { std::slice::from_raw_parts(list.names, list.count) };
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
