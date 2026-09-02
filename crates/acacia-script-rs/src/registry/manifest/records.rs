//! Record walking: the authored-field, defaults and layout-claim readers over
//! one record's ABI arrays.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use acacia_core::__private::collections::{HashMap, HashSet};

use acacia_scripting_core::authored_fields::AuthoredScriptFields;
use acacia_scripting_core::field_tlv::decode_fields;

use crate::abi::{
    FieldKind, FieldMeta, LayoutClaim, ScriptRecord, CLAIM_AXIS_COUNT, FIELD_FLAGS_KNOWN,
    FIELD_FLAG_LIST,
};
use crate::access::AccessAxis;
use crate::registry::{DeclaredLayoutClaim, RegistryError, ScriptFieldInfo};

use super::decode::{check_default_value, read_manifest_str};

/// Decode one record's authored fields and defaults into their owned host-side
/// representation. Shared by script and data records; callback, access and
/// layout-claim validation remains on the script-only path in
/// [`super::entry::build_entry`].
///
/// # Safety
///
/// `fields` must point to `field_count` initialized [`FieldMeta`]s whose field
/// and non-null asset-type spans cover their stated readable byte lengths. When
/// `field_defaults_len > 0`, `field_defaults` must point to that many readable
/// bytes. All spans must outlive the call.
pub(in crate::registry) unsafe fn decode_record_fields(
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
/// [`crate::registry::NativeScriptRegistry::register_manifest`]).
pub(super) unsafe fn read_layout_claims(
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
