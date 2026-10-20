//! Record walking: the authored-field, defaults and layout-claim readers over
//! one record's metadata.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use acacia_core::__private::collections::{HashMap, HashSet};

use acacia_scripting_core::authored_fields::AuthoredScriptFields;
use acacia_scripting_core::field_tlv::decode_fields;

use crate::access::AccessAxis;
use crate::identity::ScriptName;
use crate::registry::records::{
    FieldAttribute, FieldKind, FieldMeta, InspectorArgument, InspectorValue, ScriptRecord,
    CLAIM_AXIS_COUNT,
};
use crate::registry::{DeclaredLayoutClaim, RegistryError, ScriptFieldInfo};

use super::decode::check_default_value;

/// Decode one record's authored fields and defaults into their owned host-side
/// representation. Shared by script and data records; callback, access and
/// layout-claim validation remains on the script-only path in
/// [`super::entry::build_entry`].
pub(in crate::registry) fn decode_record_fields(
    fields: &[FieldMeta],
    field_defaults: &[u8],
    owner_kind: &str,
    owner_name: &str,
) -> Result<Vec<ScriptFieldInfo>, RegistryError> {
    let mut decoded = read_field_metas(fields, owner_kind, owner_name)?;
    read_field_defaults(field_defaults, owner_kind, owner_name, &mut decoded)?;
    Ok(decoded)
}

/// Read a record's authored-field metadata into owned [`ScriptFieldInfo`]s.
///
/// The kind and arity arrive typed, so what is left to check is what the type
/// system cannot say: that a key is non-empty, unreserved and declared once,
/// and that an asset-type name is present exactly for an
/// [`AssetRef`](FieldKind::AssetRef) and lexically usable as a catalog key.
fn read_field_metas(
    fields: &[FieldMeta],
    owner_kind: &str,
    owner_name: &str,
) -> Result<Vec<ScriptFieldInfo>, RegistryError> {
    let mut out = Vec::with_capacity(fields.len());
    let mut names = HashSet::with_capacity(fields.len());
    for meta in fields {
        let name = meta.name;
        if ((meta.replication.predict || meta.replication.interpolate)
            && !meta.replication.replicated)
            || (owner_kind == "data" && meta.replication.replicated)
        {
            return Err(RegistryError::MalformedManifest {
                reason: format!(
                    "{owner_kind} `{owner_name}` field `{name}` has invalid replication policy"
                ),
            });
        }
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
        if !names.insert(name) {
            return Err(RegistryError::MalformedManifest {
                reason: format!(
                    "{owner_kind} `{owner_name}` declares authored field `{name}` more than once"
                ),
            });
        }
        let asset_type = read_asset_type(meta, owner_kind, owner_name)?;
        check_field_attributes(meta, owner_kind, owner_name)?;
        out.push(ScriptFieldInfo {
            replication: meta.replication,
            name: name.to_owned(),
            kind: meta.kind,
            asset_type,
            list: meta.list,
            default: None,
            attributes: meta.attributes,
        });
    }
    Ok(out)
}

/// Check one field's inspector attributes for what the derive rules out but a
/// hand-written record could still carry: a range that is not finite or whose
/// minimum is above its maximum, an argument given twice, and an inspector
/// attribute that is not a derived name, sets one of its fields twice or to a
/// float that is not finite, or sits on the field twice.
fn check_field_attributes(
    meta: &FieldMeta,
    owner_kind: &str,
    owner_name: &str,
) -> Result<(), RegistryError> {
    let malformed = |problem: String| RegistryError::MalformedManifest {
        reason: format!(
            "{owner_kind} `{owner_name}` field `{}` {problem}",
            meta.name
        ),
    };
    for (index, attribute) in meta.attributes.iter().enumerate() {
        if let FieldAttribute::Range { min, max } = *attribute {
            if !min.is_finite() || !max.is_finite() {
                return Err(malformed(format!(
                    "has a range that is not finite: {min} to {max}"
                )));
            }
            if min > max {
                return Err(malformed(format!(
                    "has a range with its minimum above its maximum: {min} to {max}"
                )));
            }
        }
        if let FieldAttribute::Inspector { name, arguments } = *attribute {
            check_inspector_attribute(name, arguments).map_err(malformed)?;
        }
        let repeats = |earlier: &FieldAttribute| match (earlier, attribute) {
            (
                FieldAttribute::Inspector { name: earlier, .. },
                FieldAttribute::Inspector { name, .. },
            ) => earlier == name,
            _ => core::mem::discriminant(earlier) == core::mem::discriminant(attribute),
        };
        if meta.attributes[..index].iter().any(repeats) {
            let spelled = match *attribute {
                FieldAttribute::Inspector { name, .. } => name,
                _ => attribute.argument(),
            };
            return Err(malformed(format!("has more than one `{spelled}`")));
        }
    }
    Ok(())
}

/// Check one inspector attribute: its name a derived `<crate>::<TypeIdent>`,
/// each argument named once, and each float finite.
fn check_inspector_attribute(name: &str, arguments: &[InspectorArgument]) -> Result<(), String> {
    if ScriptName::parse(name).is_err() {
        return Err(format!(
            "has an inspector attribute named `{name}`, which is not a `<crate>::<Type>` name"
        ));
    }
    for (index, argument) in arguments.iter().enumerate() {
        if argument.name.is_empty()
            || arguments[..index]
                .iter()
                .any(|earlier| earlier.name == argument.name)
        {
            return Err(format!(
                "has an inspector attribute `{name}` with an empty or repeated argument `{}`",
                argument.name
            ));
        }
        if let InspectorValue::Float(value) = argument.value {
            if !value.is_finite() {
                return Err(format!(
                    "has an inspector attribute `{name}` whose `{}` is not finite: {value}",
                    argument.name
                ));
            }
        }
    }
    Ok(())
}

/// Validate one field's asset-type name: present exactly for an
/// [`AssetRef`](FieldKind::AssetRef), and lexically a usable catalog key.
fn read_asset_type(
    meta: &FieldMeta,
    owner_kind: &str,
    owner_name: &str,
) -> Result<Option<String>, RegistryError> {
    let name = meta.name;
    if meta.kind != FieldKind::AssetRef {
        return match meta.asset_type {
            None => Ok(None),
            Some(_) => Err(RegistryError::MalformedManifest {
                reason: format!(
                    "{owner_kind} `{owner_name}` field `{name}` has kind {:?} but carries an \
                     asset type",
                    meta.kind
                ),
            }),
        };
    }
    let asset_type = meta
        .asset_type
        .ok_or_else(|| RegistryError::MalformedManifest {
            reason: format!(
                "{owner_kind} `{owner_name}` field `{name}` is AssetRef but names no asset type"
            ),
        })?;
    if asset_type.is_empty() {
        return Err(RegistryError::MalformedManifest {
            reason: format!("{owner_kind} `{owner_name}` field `{name}` has an empty asset type"),
        });
    }
    // These are exactly DescriptorKey::new's lexical rules. Enforcing them at
    // registration leaves manifest publication infallible.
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
                "{owner_kind} `{owner_name}` field `{name}` asset type `{asset_type}` has leading \
                 or trailing ASCII whitespace"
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
    Ok(Some(asset_type.to_owned()))
}

/// Read a record's layout claims into owned [`DeclaredLayoutClaim`]s.
///
/// Each claim must name a known axis, its name must appear in that axis's
/// declared access list (a claim on an undeclared name is meaningless), and no
/// `(axis, name)` pair may repeat. `declared` is the record's five access
/// lists indexed by the wire `CLAIM_AXIS_*` value.
pub(super) fn read_layout_claims(
    record: &ScriptRecord,
    script: &str,
    declared: [&[String]; CLAIM_AXIS_COUNT],
) -> Result<Vec<DeclaredLayoutClaim>, RegistryError> {
    let claims = record.layout_claims;
    let mut out = Vec::with_capacity(claims.len());
    let mut seen = HashSet::with_capacity(claims.len());
    for claim in claims {
        let name = claim.name;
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
        if !declared[claim.axis].iter().any(|n| n == name) {
            return Err(RegistryError::MalformedManifest {
                reason: format!(
                    "script `{script}` claims a layout for `{name}` on the `{}` axis but does \
                     not declare `{}` access to it",
                    axis.label(),
                    axis.label()
                ),
            });
        }
        if !seen.insert((claim.axis, name)) {
            return Err(RegistryError::MalformedManifest {
                reason: format!(
                    "script `{script}` claims a layout for `{name}` on the `{}` axis more than \
                     once",
                    axis.label()
                ),
            });
        }
        out.push(DeclaredLayoutClaim {
            name: name.to_owned(),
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
fn read_field_defaults(
    field_defaults: &[u8],
    owner_kind: &str,
    owner_name: &str,
    fields: &mut [ScriptFieldInfo],
) -> Result<(), RegistryError> {
    if field_defaults.is_empty() {
        return Ok(());
    }
    let entries = decode_fields(field_defaults).map_err(|e| RegistryError::MalformedManifest {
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
    let table = AuthoredScriptFields::parse(field_defaults).map_err(|e| {
        RegistryError::MalformedManifest {
            reason: format!(
                "{owner_kind} `{owner_name}` field-defaults blob is not a valid payload: {e}"
            ),
        }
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
