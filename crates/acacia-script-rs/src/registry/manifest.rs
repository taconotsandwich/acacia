//! Validation and ownership conversion for plugin-provided script manifests.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use acacia_core::__private::collections::{HashMap, HashSet};

use acacia_scripting_core::authored_fields::{AuthoredFieldError, AuthoredScriptFields};
use acacia_scripting_core::field_tlv::decode_fields;
use acacia_scripting_core::glam::{Quat, Vec2, Vec3, Vec4};
use acacia_scripting_core::CallbackMask;
use uuid::Uuid;

use crate::abi::{
    AccessList, CallbackThunk, FieldKind, FieldMeta, LayoutClaim, ScriptRecord, CLAIM_AXIS_COUNT,
    FIELD_FLAGS_KNOWN, FIELD_FLAG_LIST,
};
use crate::access::AccessAxis;
use crate::identity::ScriptName;
use crate::mask::Callback;

use super::{DeclaredLayoutClaim, RegistryError, ScriptFieldInfo, ScriptTypeEntry};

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

/// Decode one record's authored fields and defaults into their owned host-side
/// representation. Shared by script and data records; callback, access and
/// layout-claim validation remains on the script-only path in [`build_entry`].
///
/// # Safety
///
/// `fields` must point to `field_count` initialized [`FieldMeta`]s whose field
/// and non-null asset-type spans cover their stated readable byte lengths. When
/// `field_defaults_len > 0`, `field_defaults` must point to that many readable
/// bytes. All spans must outlive the call.
pub(super) unsafe fn decode_record_fields(
    fields: *const FieldMeta,
    field_count: usize,
    field_defaults: *const u8,
    field_defaults_len: usize,
    owner_kind: &str,
    owner_name: &str,
) -> Result<Vec<ScriptFieldInfo>, RegistryError> {
    // SAFETY: the caller supplies a valid field-metadata span.
    let mut decoded = unsafe { read_field_metas(fields, field_count, owner_kind, owner_name) }?;
    // SAFETY: the caller supplies a valid defaults span.
    unsafe {
        read_field_defaults(
            field_defaults,
            field_defaults_len,
            owner_kind,
            owner_name,
            &mut decoded,
        )
    }?;
    Ok(decoded)
}

/// Read a record's authored-field metadata into owned [`ScriptFieldInfo`]s,
/// validating every [`FieldKind`] discriminant.
///
/// # Safety
///
/// `fields` must point to `field_count` valid [`FieldMeta`]s whose field-name
/// and non-null asset-type spans cover their stated readable byte lengths.
unsafe fn read_field_metas(
    fields: *const FieldMeta,
    field_count: usize,
    owner_kind: &str,
    owner_name: &str,
) -> Result<Vec<ScriptFieldInfo>, RegistryError> {
    if field_count == 0 {
        return Ok(Vec::new());
    }
    if fields.is_null() {
        return Err(RegistryError::MalformedManifest {
            reason: format!(
                "{owner_kind} `{owner_name}` field_count > 0 but fields pointer is null"
            ),
        });
    }
    // SAFETY: caller guarantees `fields` points to `field_count` valid FieldMetas.
    let metas: &[FieldMeta] = unsafe { core::slice::from_raw_parts(fields, field_count) };
    let mut out = Vec::with_capacity(metas.len());
    let mut names = HashSet::with_capacity(metas.len());
    for meta in metas {
        // SAFETY: each FieldMeta's field-name and asset-type spans are valid
        // readable bytes per contract.
        let (name, raw_asset_type) = unsafe {
            (
                read_manifest_str(meta.name_ptr, meta.name_len),
                read_manifest_str(meta.asset_type_ptr, meta.asset_type_len),
            )
        };
        let name = name.ok_or_else(|| RegistryError::MalformedManifest {
            reason: format!("{owner_kind} `{owner_name}` field name is null or not valid UTF-8"),
        })?;
        if name.is_empty() {
            return Err(RegistryError::MalformedManifest {
                reason: format!("{owner_kind} `{owner_name}` has an empty authored field name"),
            });
        }
        if name == "__acacia" {
            return Err(RegistryError::MalformedManifest {
                reason: format!(
                    "{owner_kind} `{owner_name}` field `{name}` uses the reserved {owner_kind} \
                     metadata name"
                ),
            });
        }
        if !names.insert(name.clone()) {
            return Err(RegistryError::MalformedManifest {
                reason: format!(
                    "{owner_kind} `{owner_name}` declares authored field `{name}` more than once"
                ),
            });
        }
        let kind =
            FieldKind::from_u32(meta.kind).ok_or_else(|| RegistryError::MalformedManifest {
                reason: format!(
                    "{owner_kind} `{owner_name}` field `{name}` has unknown field kind {}",
                    meta.kind
                ),
            })?;
        let asset_span_present = !meta.asset_type_ptr.is_null();
        let asset_type = if kind == FieldKind::AssetRef {
            if !asset_span_present {
                return Err(RegistryError::MalformedManifest {
                    reason: format!(
                        "{owner_kind} `{owner_name}` field `{name}` is AssetRef but its asset type span is null"
                    ),
                });
            }
            let asset_type = raw_asset_type.ok_or_else(|| RegistryError::MalformedManifest {
                reason: format!(
                    "{owner_kind} `{owner_name}` field `{name}` asset type is not valid UTF-8"
                ),
            })?;
            if asset_type.is_empty() {
                return Err(RegistryError::MalformedManifest {
                    reason: format!(
                        "{owner_kind} `{owner_name}` field `{name}` has an empty asset type"
                    ),
                });
            }
            // These are exactly DescriptorKey::new's lexical rules. Enforcing
            // them at registration leaves manifest publication infallible.
            if !asset_type.is_ascii() {
                return Err(RegistryError::MalformedManifest {
                    reason: format!(
                        "{owner_kind} `{owner_name}` field `{name}` asset type `{asset_type}` is not ASCII"
                    ),
                });
            }
            if asset_type.trim_ascii() != asset_type {
                return Err(RegistryError::MalformedManifest {
                    reason: format!(
                        "{owner_kind} `{owner_name}` field `{name}` asset type `{asset_type}` has leading or trailing ASCII whitespace"
                    ),
                });
            }
            if asset_type.chars().any(char::is_control) {
                return Err(RegistryError::MalformedManifest {
                    reason: format!(
                        "{owner_kind} `{owner_name}` field `{name}` asset type contains a control character"
                    ),
                });
            }
            Some(asset_type)
        } else {
            if asset_span_present || meta.asset_type_len != 0 {
                return Err(RegistryError::MalformedManifest {
                    reason: format!(
                        "{owner_kind} `{owner_name}` field `{name}` has kind {kind:?} but carries an asset type span"
                    ),
                });
            }
            None
        };
        // Refuse a flag this revision does not define rather than ignoring it: a
        // plugin that sets one means something by it, and quietly dropping the
        // meaning is how a field silently loses its arity.
        let unknown = meta.flags & !FIELD_FLAGS_KNOWN;
        if unknown != 0 {
            return Err(RegistryError::MalformedManifest {
                reason: format!(
                    "{owner_kind} `{owner_name}` field `{name}` has unknown field flags {unknown:#x}"
                ),
            });
        }
        let list = meta.flags & FIELD_FLAG_LIST != 0;
        out.push(ScriptFieldInfo {
            name,
            kind,
            asset_type,
            list,
            default: None,
        });
    }
    Ok(out)
}

/// Read a record's layout claims into owned [`DeclaredLayoutClaim`]s.
///
/// Each claim must name a known axis, its name must appear in that axis's
/// declared access list (a claim on an undeclared name is meaningless), and no
/// `(axis, name)` pair may repeat. `declared` is the record's five access
/// lists indexed by the wire `CLAIM_AXIS_*` value.
///
/// # Safety
///
/// `record.layout_claims` must point to `record.layout_claim_count` valid
/// [`LayoutClaim`]s whose name spans are valid UTF-8 (per
/// [`super::NativeScriptRegistry::register_manifest`]).
unsafe fn read_layout_claims(
    record: &ScriptRecord,
    script: &str,
    declared: [&[String]; CLAIM_AXIS_COUNT],
) -> Result<Vec<DeclaredLayoutClaim>, RegistryError> {
    if record.layout_claim_count == 0 {
        return Ok(Vec::new());
    }
    if record.layout_claims.is_null() {
        return Err(RegistryError::MalformedManifest {
            reason: format!(
                "script `{script}` layout_claim_count > 0 but layout_claims pointer is null"
            ),
        });
    }
    // SAFETY: caller guarantees the pointer covers `layout_claim_count` claims.
    let claims: &[LayoutClaim] =
        unsafe { core::slice::from_raw_parts(record.layout_claims, record.layout_claim_count) };
    let mut out = Vec::with_capacity(claims.len());
    let mut seen = HashSet::with_capacity(claims.len());
    for claim in claims {
        // SAFETY: each claim's name span is valid UTF-8 per contract.
        let name =
            unsafe { read_manifest_str(claim.name.ptr, claim.name.len) }.ok_or_else(|| {
                RegistryError::MalformedManifest {
                    reason: format!(
                        "script `{script}` layout-claim name is null or not valid UTF-8"
                    ),
                }
            })?;
        if name.is_empty() {
            return Err(RegistryError::MalformedManifest {
                reason: format!("script `{script}` has an empty layout-claim name"),
            });
        }
        let axis = AccessAxis::from_claim_axis(claim.axis).ok_or_else(|| {
            RegistryError::MalformedManifest {
                reason: format!(
                    "script `{script}` layout claim on `{name}` has unknown axis {}",
                    claim.axis
                ),
            }
        })?;
        if !declared[claim.axis].iter().any(|n| n == &name) {
            return Err(RegistryError::MalformedManifest {
                reason: format!(
                    "script `{script}` claims a layout for `{name}` on the `{}` axis but does \
                     not declare `{}` access to it",
                    axis.label(),
                    axis.label()
                ),
            });
        }
        if !seen.insert((claim.axis, name.clone())) {
            return Err(RegistryError::MalformedManifest {
                reason: format!(
                    "script `{script}` claims a layout for `{name}` on the `{}` axis more than \
                     once",
                    axis.label()
                ),
            });
        }
        out.push(DeclaredLayoutClaim {
            name,
            axis,
            size: claim.size,
            align: claim.align,
        });
    }
    Ok(out)
}

/// Decode a record's field-defaults blob and attach each value to its declared
/// field's [`ScriptFieldInfo::default`].
///
/// The blob's keys must each match a declared `#[field]` name (no unknowns, no
/// duplicates), and every value must pass the same typed reader the attach
/// path applies - a default the field could not deserialize is a malformed
/// manifest, caught at registration instead of first attach.
///
/// # Safety
///
/// When `field_defaults_len > 0`, `field_defaults` must point to that many
/// readable bytes.
unsafe fn read_field_defaults(
    field_defaults: *const u8,
    field_defaults_len: usize,
    owner_kind: &str,
    owner_name: &str,
    fields: &mut [ScriptFieldInfo],
) -> Result<(), RegistryError> {
    if field_defaults_len == 0 {
        return Ok(());
    }
    if field_defaults.is_null() {
        return Err(RegistryError::MalformedManifest {
            reason: format!(
                "{owner_kind} `{owner_name}` field_defaults_len > 0 but field_defaults pointer is null"
            ),
        });
    }
    // SAFETY: caller guarantees the span covers `field_defaults_len` bytes.
    let bytes: &[u8] = unsafe { core::slice::from_raw_parts(field_defaults, field_defaults_len) };
    let entries = decode_fields(bytes).map_err(|e| RegistryError::MalformedManifest {
        reason: format!(
            "{owner_kind} `{owner_name}` field-defaults blob is not a valid payload: {e}"
        ),
    })?;
    let mut keys = HashSet::with_capacity(entries.len());
    for (key, _) in &entries {
        if !keys.insert(key.clone()) {
            return Err(RegistryError::MalformedManifest {
                reason: format!(
                    "{owner_kind} `{owner_name}` field-defaults blob repeats the key `{key}`"
                ),
            });
        }
        if !fields.iter().any(|f| &f.name == key) {
            return Err(RegistryError::MalformedManifest {
                reason: format!(
                    "{owner_kind} `{owner_name}` field-defaults blob carries unknown key `{key}`: no \
                     `#[field]` of that name is declared"
                ),
            });
        }
    }
    let table =
        AuthoredScriptFields::parse(bytes).map_err(|e| RegistryError::MalformedManifest {
            reason: format!(
                "{owner_kind} `{owner_name}` field-defaults blob is not a valid payload: {e}"
            ),
        })?;
    let mut defaults: HashMap<String, _> = entries.into_iter().collect();
    for field in fields.iter_mut() {
        let Some(value) = defaults.remove(&field.name) else {
            continue;
        };
        check_default_value(&table, field).map_err(|e| RegistryError::MalformedManifest {
            reason: format!(
                "{owner_kind} `{owner_name}` default for field `{}` does not fit its declared kind: {e}",
                field.name
            ),
        })?;
        field.default = Some(value);
    }
    Ok(())
}

/// Run one declared field's default through the same typed reader the attach
/// path applies to authored values, discarding the decoded result.
fn check_default_value(
    table: &AuthoredScriptFields,
    field: &ScriptFieldInfo,
) -> Result<(), AuthoredFieldError> {
    let key = field.name.as_str();
    if field.list {
        match field.kind {
            FieldKind::Bool => table.read_list::<bool>(key).map(drop),
            FieldKind::I8 => table.read_list::<i8>(key).map(drop),
            FieldKind::I16 => table.read_list::<i16>(key).map(drop),
            FieldKind::I32 => table.read_list::<i32>(key).map(drop),
            FieldKind::I64 => table.read_list::<i64>(key).map(drop),
            FieldKind::U8 => table.read_list::<u8>(key).map(drop),
            FieldKind::U16 => table.read_list::<u16>(key).map(drop),
            FieldKind::U32 => table.read_list::<u32>(key).map(drop),
            FieldKind::U64 => table.read_list::<u64>(key).map(drop),
            FieldKind::F32 => table.read_list::<f32>(key).map(drop),
            FieldKind::F64 => table.read_list::<f64>(key).map(drop),
            FieldKind::Char => table.read_list::<char>(key).map(drop),
            FieldKind::String => table.read_list::<String>(key).map(drop),
            FieldKind::Vec2 => table.read_list::<Vec2>(key).map(drop),
            FieldKind::Vec3 => table.read_list::<Vec3>(key).map(drop),
            FieldKind::Vec4 => table.read_list::<Vec4>(key).map(drop),
            FieldKind::Quat => table.read_list::<Quat>(key).map(drop),
            FieldKind::NodeRef | FieldKind::AssetRef => {
                let texts = table.read_list::<String>(key)?;
                for (index, text) in texts.iter().flatten().enumerate() {
                    check_ref_uuid(text, &format!("{key}[{index}]"))?;
                }
                Ok(())
            }
        }
    } else {
        match field.kind {
            FieldKind::Bool => table.read_bool(key).map(drop),
            FieldKind::I8 => table.read_i8(key).map(drop),
            FieldKind::I16 => table.read_i16(key).map(drop),
            FieldKind::I32 => table.read_i32(key).map(drop),
            FieldKind::I64 => table.read_i64(key).map(drop),
            FieldKind::U8 => table.read_u8(key).map(drop),
            FieldKind::U16 => table.read_u16(key).map(drop),
            FieldKind::U32 => table.read_u32(key).map(drop),
            FieldKind::U64 => table.read_u64(key).map(drop),
            FieldKind::F32 => table.read_f32(key).map(drop),
            FieldKind::F64 => table.read_f64(key).map(drop),
            FieldKind::Char => table.read_char(key).map(drop),
            FieldKind::String => table.read_string(key).map(drop),
            FieldKind::Vec2 => table.read_vec2(key).map(drop),
            FieldKind::Vec3 => table.read_vec3(key).map(drop),
            FieldKind::Vec4 => table.read_vec4(key).map(drop),
            FieldKind::Quat => table.read_quat(key).map(drop),
            FieldKind::NodeRef | FieldKind::AssetRef => {
                if let Some(text) = table.read_string(key)? {
                    check_ref_uuid(&text, key)?;
                }
                Ok(())
            }
        }
    }
}

/// Validate a reference field's authored text: empty (after trimming) means
/// unset, anything else must parse as a UUID. Mirrors the plugin-side
/// reference reader's rule, restated here because that reader lives behind the
/// `plugin` feature the host does not enable.
fn check_ref_uuid(text: &str, slot: &str) -> Result<(), AuthoredFieldError> {
    let trimmed = text.trim_ascii();
    if trimmed.is_empty() {
        return Ok(());
    }
    Uuid::parse_str(trimmed)
        .map(drop)
        .map_err(|e| AuthoredFieldError::TypeMismatch {
            field: slot.to_owned(),
            expected: "reference UUID",
            detail: e.to_string(),
        })
}

/// Copy a `(ptr, len)` UTF-8 span into an owned `String`. `len == 0` yields the
/// empty string. Returns `None` for a null pointer (with `len > 0`) or invalid
/// UTF-8.
///
/// # Safety
///
/// When `len > 0`, `ptr` must point to `len` readable bytes.
pub(super) unsafe fn read_manifest_str(ptr: *const u8, len: usize) -> Option<String> {
    if len == 0 {
        return Some(String::new());
    }
    if ptr.is_null() {
        return None;
    }
    // SAFETY: caller guarantees `ptr` is valid for `len` bytes.
    let bytes = unsafe { core::slice::from_raw_parts(ptr, len) };
    core::str::from_utf8(bytes).ok().map(|s| s.to_owned())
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
