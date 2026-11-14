//! Record walking: the authored-field, defaults and layout-claim readers over
//! one record's metadata.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use acacia_core::__private::collections::HashSet;

use acacia_binary::binary_value::decode_table;
use acacia_scripting_core::authored_fields::AuthoredScriptFields;

use crate::access::AccessAxis;
use crate::identity::ScriptName;
use crate::registry::records::{
    CLAIM_AXIS_COUNT, FieldAttribute, FieldContainer, FieldKind, FieldMeta, InspectorArgument,
    InspectorValue, ScriptRecord,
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
        if name.contains('.') {
            return Err(RegistryError::MalformedManifest {
                reason: format!(
                    "{owner_kind} `{owner_name}` field `{name}` has a '.' in its name, which \
                     separates struct members"
                ),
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
        check_shape(meta, owner_kind, owner_name)?;
        let children =
            read_field_metas(meta.children, owner_kind, &format!("{owner_name}.{name}"))?;
        out.push(ScriptFieldInfo {
            replication: meta.replication,
            name: name.to_owned(),
            kind: meta.kind,
            asset_type,
            container: meta.container,
            default: None,
            attributes: meta.attributes,
            former_names: meta.former_names,
            children,
            variants: meta.variants,
        });
    }
    check_former_names(fields, &names, owner_kind, owner_name)?;
    Ok(out)
}

/// Check that a field carries members exactly when it is a struct and variants
/// exactly when it is an enum, and that an enum's variants are distinct,
/// non-empty names. A dictionary is a table of one single `Key` and one single
/// `Value`, and its key is no reference, as C# requires. A collection of
/// structs stores each element, key or value as one flat row of scalar leaves,
/// so each must hold at least one leaf and no collection.
fn check_shape(meta: &FieldMeta, owner_kind: &str, owner_name: &str) -> Result<(), RegistryError> {
    let variants = meta.variants;
    let problem = if meta.kind != FieldKind::Table && !meta.children.is_empty() {
        "struct members on a field that is not a struct"
    } else if meta.kind != FieldKind::Enum && !variants.is_empty() {
        "enum variants on a field that is not an enum"
    } else if meta.kind == FieldKind::Enum && variants.is_empty() {
        "an enum with no variants"
    } else if variants.iter().any(|variant| variant.is_empty()) {
        "an empty variant name"
    } else if (1..variants.len()).any(|index| variants[..index].contains(&variants[index])) {
        "a variant name more than once"
    } else if meta.container == FieldContainer::Dictionary && !dictionary_rows(meta.children) {
        "a dictionary whose rows are not one `Key` and one `Value`"
    } else if meta.container == FieldContainer::Dictionary
        && matches!(
            meta.children[0].kind,
            FieldKind::NodeRef | FieldKind::AssetRef
        )
    {
        "a dictionary key that is a reference"
    } else if !elements_flatten(meta) {
        "struct elements that hold a list or no member"
    } else {
        return Ok(());
    };
    Err(RegistryError::MalformedManifest {
        reason: format!(
            "{owner_kind} `{owner_name}` field `{}` lists {problem}",
            meta.name
        ),
    })
}

/// Whether a dictionary's members are exactly one single `Key` and one single
/// `Value`, in that order.
fn dictionary_rows(members: &[FieldMeta]) -> bool {
    matches!(members, [key, value]
        if key.name == "Key"
            && value.name == "Value"
            && key.container == FieldContainer::Single
            && value.container == FieldContainer::Single)
}

/// Whether every struct a collection field holds - each list or set element,
/// each dictionary key or value - flattens to a row of at least one leaf.
fn elements_flatten(meta: &FieldMeta) -> bool {
    let row = |members: &[FieldMeta]| matches!(element_leaves(members), Some(1..));
    match meta.container {
        FieldContainer::Single => true,
        FieldContainer::List | FieldContainer::Set => {
            meta.kind != FieldKind::Table || row(meta.children)
        }
        FieldContainer::Dictionary => meta
            .children
            .iter()
            .all(|role| role.kind != FieldKind::Table || row(role.children)),
    }
}

/// The number of scalar leaves a struct element flattens to, or `None` when a
/// member at any depth is a collection.
fn element_leaves(members: &[FieldMeta]) -> Option<usize> {
    members
        .iter()
        .try_fold(0, |count, member| match (member.container, member.kind) {
            (FieldContainer::Single, FieldKind::Table) => {
                Some(count + element_leaves(member.children)?)
            }
            (FieldContainer::Single, _) => Some(count + 1),
            _ => None,
        })
}

/// Check each field's former keys for what the derive rules out but a
/// hand-written record could still carry: an empty or reserved key, one that is
/// a field's own name, and one listed twice, so one authored key never fills
/// two fields.
fn check_former_names(
    fields: &[FieldMeta],
    names: &HashSet<&str>,
    owner_kind: &str,
    owner_name: &str,
) -> Result<(), RegistryError> {
    let mut claimed = HashSet::new();
    for meta in fields {
        for &former in meta.former_names {
            let problem = if former.is_empty() {
                "an empty former name"
            } else if former == "__acacia" {
                "the reserved metadata name as a former name"
            } else if names.contains(former) {
                "another field's name as a former name"
            } else if !claimed.insert(former) {
                "a former name more than once"
            } else {
                continue;
            };
            return Err(RegistryError::MalformedManifest {
                reason: format!(
                    "{owner_kind} `{owner_name}` field `{}` lists {problem} ({former:?})",
                    meta.name
                ),
            });
        }
    }
    Ok(())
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
    if ScriptName::parse_rust(name).is_err() {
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
        if let InspectorValue::Float(value) = argument.value
            && !value.is_finite()
        {
            return Err(format!(
                "has an inspector attribute `{name}` whose `{}` is not finite: {value}",
                argument.name
            ));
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
/// The blob must decode strictly (a repeated key makes it invalid), its keys
/// must each match a declared `#[field]` name, and every value must pass the
/// same typed reader the attach path applies - a default the field could not
/// deserialize is a malformed manifest, caught at registration instead of
/// first attach.
fn read_field_defaults(
    field_defaults: &[u8],
    owner_kind: &str,
    owner_name: &str,
    fields: &mut [ScriptFieldInfo],
) -> Result<(), RegistryError> {
    if field_defaults.is_empty() {
        return Ok(());
    }
    let mut defaults =
        decode_table(field_defaults).map_err(|e| RegistryError::MalformedManifest {
            reason: format!(
                "{owner_kind} `{owner_name}` field-defaults blob is not a valid payload: {e}"
            ),
        })?;
    for key in defaults.keys() {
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
