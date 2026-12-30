//! Live-reload conversion for variable-size (dynamic) script fields.

use std::collections::BTreeMap;

use crate::ScriptReferenceTable;

use super::super::cursor::write_i32;
use super::super::dynamic_field::scalar::{write_dynamic_ref, write_dynamic_string};
use super::super::dynamic_field::validation::normalize_collection_payload;
use super::super::dynamic_field::{dictionary_row_values, is_null_value};
use super::super::hash_collection::HashCollectionSpec;
use super::super::resource::FieldMapResource;
use super::super::types::{
    AggregateLeaf, DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_BOOL, DYNAMIC_TAG_CHAR, DYNAMIC_TAG_F32, DYNAMIC_TAG_F64,
    DYNAMIC_TAG_I8, DYNAMIC_TAG_I16, DYNAMIC_TAG_I32, DYNAMIC_TAG_I64, DYNAMIC_TAG_QUATERNION, DYNAMIC_TAG_STRING,
    DYNAMIC_TAG_U8, DYNAMIC_TAG_U16, DYNAMIC_TAG_U32, DYNAMIC_TAG_U64, DYNAMIC_TAG_VECTOR2, DYNAMIC_TAG_VECTOR3,
    DYNAMIC_TAG_VECTOR4, DynamicFieldEntry, DynamicFieldKind, DynamicReferenceRole, FIELD_TAG_ASSET_REF,
    FIELD_TAG_NODE_REF, FIELD_TAG_REFERENCE_RID, ReferenceFieldRole,
};
use super::{
    LiveAggregateLeafType, LiveFieldFallback, LiveFieldType, LiveRoleType, LiveScriptFieldTypes,
    dynamic_field_live_type, live_f32, live_f64, live_u64, scalar_tag_name, scalar_tags_compatible,
    validate_live_reference_rid, value_type_name,
};

/// Convert one live dynamic field value into its reloaded wire payload, or
/// return a fallback record naming both types so the caller keeps the
/// declaration initializer.
pub fn live_dynamic_value_to_binary(
    value: &acacia_binary::Value,
    field: &DynamicFieldEntry,
    field_map: &FieldMapResource,
    owner_type_id: u64,
    old_types: &LiveScriptFieldTypes,
    reference_table: Option<&ScriptReferenceTable>,
) -> Result<Vec<u8>, LiveFieldFallback> {
    let old_type = old_types.get_for_field(&field.name, &field.former_names);
    let new_type = dynamic_field_live_type(field_map, owner_type_id, field);
    let ctx = LiveDynamicContext {
        field_map,
        owner_type_id,
        field_name: &field.name,
        reference_table,
    };
    ctx.encode_field(value, field, old_type, &new_type)
}

#[derive(Clone, Copy)]
enum RolePath {
    Scalar,
    Element,
    DictionaryKey,
    DictionaryValue,
}

impl RolePath {
    fn reference_role(self) -> DynamicReferenceRole {
        match self {
            Self::Scalar | Self::DictionaryValue => DynamicReferenceRole::Value,
            Self::Element | Self::DictionaryKey => DynamicReferenceRole::Element,
        }
    }

    fn format_role(self, field_name: &str) -> String {
        match self {
            Self::Scalar => field_name.to_owned(),
            Self::Element => format!("{field_name}[]"),
            Self::DictionaryKey => format!("{field_name}.Key"),
            Self::DictionaryValue => format!("{field_name}.Value"),
        }
    }

    fn format_leaf(self, field_name: &str, leaf_path: &str) -> String {
        match self {
            Self::Scalar => format!("{field_name}.{leaf_path}"),
            Self::Element => format!("{field_name}[].{leaf_path}"),
            Self::DictionaryKey => format!("{field_name}.Key.{leaf_path}"),
            Self::DictionaryValue => format!("{field_name}.Value.{leaf_path}"),
        }
    }
}

struct DynamicRoleSpec<'a> {
    tag: u8,
    layout: &'a [AggregateLeaf],
    old_role: Option<&'a LiveRoleType>,
    new_role: &'a LiveRoleType,
    path: RolePath,
}

struct LiveDynamicContext<'a> {
    field_map: &'a FieldMapResource,
    owner_type_id: u64,
    field_name: &'a str,
    reference_table: Option<&'a ScriptReferenceTable>,
}

impl LiveDynamicContext<'_> {
    fn encode_field(
        &self,
        value: &acacia_binary::Value,
        field: &DynamicFieldEntry,
        old_type: Option<&LiveFieldType>,
        new_type: &LiveFieldType,
    ) -> Result<Vec<u8>, LiveFieldFallback> {
        let whole_fallback = || LiveFieldFallback {
            field: field.name.clone(),
            from_type: old_type
                .map(LiveFieldType::display_name)
                .unwrap_or_else(|| value_type_name(value).to_owned()),
            to_type: new_type.display_name(),
        };
        let mut bytes = Vec::new();
        match (field.kind, new_type) {
            (DynamicFieldKind::Scalar, LiveFieldType::Scalar(new_role)) => {
                let old_role = match old_type {
                    Some(LiveFieldType::Scalar(role)) => Some(role),
                    Some(_) => return Err(whole_fallback()),
                    None => None,
                };
                let spec = DynamicRoleSpec {
                    tag: field.value_tag,
                    layout: &field.value_layout,
                    old_role,
                    new_role,
                    path: RolePath::Scalar,
                };
                self.check_role_compatible(&spec, &whole_fallback)?;
                self.write_role(&mut bytes, &spec, value, &whole_fallback)?;
            }
            (
                DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set,
                LiveFieldType::Array(new_role) | LiveFieldType::List(new_role) | LiveFieldType::Set(new_role),
            ) => {
                let old_role = match old_type {
                    Some(LiveFieldType::Array(role) | LiveFieldType::List(role) | LiveFieldType::Set(role)) => {
                        Some(role)
                    }
                    Some(_) => return Err(whole_fallback()),
                    None => None,
                };
                let spec = DynamicRoleSpec {
                    tag: field.element_tag,
                    layout: &field.element_layout,
                    old_role,
                    new_role,
                    path: RolePath::Element,
                };
                self.check_role_compatible(&spec, &whole_fallback)?;
                if is_null_value(value) {
                    write_i32(&mut bytes, -1);
                    return Ok(bytes);
                }
                let arr = value.as_array().ok_or_else(whole_fallback)?;
                write_i32(&mut bytes, i32::try_from(arr.len()).map_err(|_| whole_fallback())?);
                for item in arr {
                    self.write_role(&mut bytes, &spec, item, &whole_fallback)?;
                }
                if field.kind == DynamicFieldKind::Set {
                    return normalize_collection_payload(
                        bytes,
                        HashCollectionSpec::Set {
                            element_tag: field.element_tag,
                        },
                    )
                    .ok_or_else(whole_fallback);
                }
            }
            (
                DynamicFieldKind::Dictionary,
                LiveFieldType::Dictionary {
                    key: new_key,
                    value: new_value,
                },
            ) => {
                let (old_key, old_value) = match old_type {
                    Some(LiveFieldType::Dictionary { key, value }) => (Some(key), Some(value)),
                    Some(_) => return Err(whole_fallback()),
                    None => (None, None),
                };
                let key_spec = DynamicRoleSpec {
                    tag: field.key_tag,
                    layout: &field.key_layout,
                    old_role: old_key,
                    new_role: new_key,
                    path: RolePath::DictionaryKey,
                };
                let value_spec = DynamicRoleSpec {
                    tag: field.value_tag,
                    layout: &field.value_layout,
                    old_role: old_value,
                    new_role: new_value,
                    path: RolePath::DictionaryValue,
                };
                self.check_role_compatible(&key_spec, &whole_fallback)?;
                self.check_role_compatible(&value_spec, &whole_fallback)?;
                if is_null_value(value) {
                    write_i32(&mut bytes, -1);
                    return Ok(bytes);
                }
                let rows = value.as_array().ok_or_else(whole_fallback)?;
                write_i32(&mut bytes, i32::try_from(rows.len()).map_err(|_| whole_fallback())?);
                for row in rows {
                    let (key, val) = dictionary_row_values(row).ok_or_else(whole_fallback)?;
                    self.write_role(&mut bytes, &key_spec, key, &whole_fallback)?;
                    self.write_role(&mut bytes, &value_spec, val, &whole_fallback)?;
                }
                return normalize_collection_payload(
                    bytes,
                    HashCollectionSpec::Dictionary {
                        key_tag: field.key_tag,
                        value_tag: field.value_tag,
                    },
                )
                .ok_or_else(whole_fallback);
            }
            _ => return Err(whole_fallback()),
        }
        Ok(bytes)
    }

    fn check_role_compatible(
        &self,
        spec: &DynamicRoleSpec<'_>,
        whole_fallback: &dyn Fn() -> LiveFieldFallback,
    ) -> Result<(), LiveFieldFallback> {
        let Some(old_role) = spec.old_role else {
            return Ok(());
        };
        if spec.new_role.tag == DYNAMIC_TAG_AGGREGATE {
            if old_role.tag != DYNAMIC_TAG_AGGREGATE || spec.layout.is_empty() {
                return Err(whole_fallback());
            }
            for (leaf, new_leaf_type) in spec.layout.iter().zip(&spec.new_role.aggregate_leaves) {
                if let Some(old_leaf) = find_old_aggregate_leaf(&old_role.aggregate_leaves, leaf)
                    && !scalar_tags_compatible(old_leaf.tag, leaf.tag)
                {
                    return Err(LiveFieldFallback {
                        field: spec.path.format_leaf(self.field_name, &leaf.path),
                        from_type: leaf_type_display_name(old_leaf.tag, old_leaf.reference_contract.as_deref()),
                        to_type: leaf_type_display_name(new_leaf_type.tag, new_leaf_type.reference_contract.as_deref()),
                    });
                }
            }
            return Ok(());
        }
        if old_role.tag == DYNAMIC_TAG_AGGREGATE || !scalar_tags_compatible(old_role.tag, spec.new_role.tag) {
            return Err(whole_fallback());
        }
        Ok(())
    }

    fn write_role(
        &self,
        out: &mut Vec<u8>,
        spec: &DynamicRoleSpec<'_>,
        value: &acacia_binary::Value,
        whole_fallback: &dyn Fn() -> LiveFieldFallback,
    ) -> Result<(), LiveFieldFallback> {
        if spec.tag == DYNAMIC_TAG_AGGREGATE {
            return self.write_aggregate(out, spec, value);
        }
        if !spec.layout.is_empty() {
            return Err(whole_fallback());
        }
        let old_tag = spec.old_role.map(|r| r.tag);
        self.write_scalar(
            out,
            spec.tag,
            old_tag,
            value,
            ReferenceFieldRole::Dynamic {
                role: spec.path.reference_role(),
                aggregate_path: None,
            },
        )
        .ok_or_else(whole_fallback)
    }

    fn write_aggregate(
        &self,
        out: &mut Vec<u8>,
        spec: &DynamicRoleSpec<'_>,
        value: &acacia_binary::Value,
    ) -> Result<(), LiveFieldFallback> {
        let role_fallback = || LiveFieldFallback {
            field: spec.path.format_role(self.field_name),
            from_type: if is_null_value(value) {
                "null".to_owned()
            } else {
                value_type_name(value).to_owned()
            },
            to_type: spec.new_role.display_name(),
        };
        if spec.layout.is_empty() {
            return Err(role_fallback());
        }
        let table = value
            .as_table()
            .filter(|_| !is_null_value(value))
            .ok_or_else(role_fallback)?;
        let mut leaves = BTreeMap::new();
        if flatten_live_aggregate_table(table, "", &mut leaves).is_none() {
            return Err(role_fallback());
        }

        let mut body = Vec::new();
        for (leaf, new_leaf_type) in spec.layout.iter().zip(&spec.new_role.aggregate_leaves) {
            let old_leaf = spec
                .old_role
                .and_then(|role| find_old_aggregate_leaf(&role.aggregate_leaves, leaf));

            // A newly added leaf (absent from the previous struct layout when
            // old metadata is known, or absent from the table) takes C#'s
            // default(T) wire representation.
            let live_value = if spec.old_role.is_some() && old_leaf.is_none() {
                None
            } else {
                find_live_leaf_value(&leaves, leaf)
            };

            let ok = match live_value {
                Some(leaf_value) => self.write_scalar(
                    &mut body,
                    leaf.tag,
                    old_leaf.map(|l| l.tag),
                    leaf_value,
                    ReferenceFieldRole::Dynamic {
                        role: spec.path.reference_role(),
                        aggregate_path: Some(leaf.path.clone()),
                    },
                ),
                None => write_default_scalar(&mut body, leaf.tag),
            };
            if ok.is_none() {
                let from_type = old_leaf
                    .map(|l| leaf_type_display_name(l.tag, l.reference_contract.as_deref()))
                    .or_else(|| {
                        live_value.map(|v| {
                            if is_null_value(v) {
                                "null".to_owned()
                            } else {
                                value_type_name(v).to_owned()
                            }
                        })
                    })
                    .unwrap_or_else(|| "unknown".to_owned());
                return Err(LiveFieldFallback {
                    field: spec.path.format_leaf(self.field_name, &leaf.path),
                    from_type,
                    to_type: leaf_type_display_name(new_leaf_type.tag, new_leaf_type.reference_contract.as_deref()),
                });
            }
        }
        let body_len = i32::try_from(body.len()).map_err(|_| role_fallback())?;
        write_i32(out, body_len);
        out.extend_from_slice(&body);
        Ok(())
    }

    fn write_scalar(
        &self,
        out: &mut Vec<u8>,
        tag: u8,
        old_tag: Option<u8>,
        value: &acacia_binary::Value,
        role: ReferenceFieldRole,
    ) -> Option<()> {
        match tag {
            DYNAMIC_TAG_F32 => {
                let mut v = live_f32(value, old_tag)?;
                if v == 0.0 {
                    v = 0.0;
                } else if v.is_nan() {
                    v = f32::NAN;
                }
                out.extend_from_slice(&v.to_le_bytes());
            }
            DYNAMIC_TAG_I32 => {
                let v = i32::try_from(value.as_integer()?).ok()?;
                out.extend_from_slice(&v.to_le_bytes());
            }
            DYNAMIC_TAG_BOOL => {
                out.push(u8::from(value.as_bool()?));
            }
            DYNAMIC_TAG_F64 => {
                let mut v = live_f64(value, old_tag)?;
                if v == 0.0 {
                    v = 0.0;
                } else if v.is_nan() {
                    v = f64::NAN;
                }
                out.extend_from_slice(&v.to_le_bytes());
            }
            DYNAMIC_TAG_I64 => {
                out.extend_from_slice(&value.as_integer()?.to_le_bytes());
            }
            DYNAMIC_TAG_I16 => {
                let v = i16::try_from(value.as_integer()?).ok()?;
                out.extend_from_slice(&v.to_le_bytes());
            }
            DYNAMIC_TAG_U32 => {
                let v = u32::try_from(value.as_integer()?).ok()?;
                out.extend_from_slice(&v.to_le_bytes());
            }
            DYNAMIC_TAG_U64 => {
                let v = live_u64(value, old_tag)?;
                out.extend_from_slice(&v.to_le_bytes());
            }
            DYNAMIC_TAG_VECTOR2 => write_live_dynamic_vector(out, value, 2)?,
            DYNAMIC_TAG_VECTOR3 => write_live_dynamic_vector(out, value, 3)?,
            DYNAMIC_TAG_VECTOR4 | DYNAMIC_TAG_QUATERNION => write_live_dynamic_vector(out, value, 4)?,
            DYNAMIC_TAG_U8 => {
                let v = u8::try_from(value.as_integer()?).ok()?;
                out.push(v);
            }
            DYNAMIC_TAG_STRING => {
                if is_null_value(value) {
                    write_i32(out, -1);
                } else {
                    write_dynamic_string(out, value.as_str()?);
                }
            }
            DYNAMIC_TAG_I8 => {
                let v = i8::try_from(value.as_integer()?).ok()?;
                out.push(v as u8);
            }
            DYNAMIC_TAG_U16 => {
                let v = u16::try_from(value.as_integer()?).ok()?;
                out.extend_from_slice(&v.to_le_bytes());
            }
            DYNAMIC_TAG_CHAR => {
                let v = if let Some(integer) = value.as_integer() {
                    u16::try_from(integer).ok()?
                } else if old_tag.is_none() {
                    let mut chars = value.as_str()?.chars();
                    let ch = chars.next()?;
                    if chars.next().is_some() {
                        return None;
                    }
                    u16::try_from(ch as u32).ok()?
                } else {
                    return None;
                };
                out.extend_from_slice(&v.to_le_bytes());
            }
            FIELD_TAG_ASSET_REF | FIELD_TAG_NODE_REF => {
                write_dynamic_ref(out, value)?;
            }
            FIELD_TAG_REFERENCE_RID => {
                let rid = if is_null_value(value) {
                    0
                } else {
                    u64::try_from(value.as_integer()?).ok()?
                };
                if !validate_live_reference_rid(
                    rid,
                    self.field_map,
                    self.owner_type_id,
                    self.field_name,
                    &role,
                    self.reference_table,
                ) {
                    return None;
                }
                out.extend_from_slice(&rid.to_le_bytes());
            }
            _ => return None,
        }
        Some(())
    }
}

fn write_live_dynamic_vector(out: &mut Vec<u8>, value: &acacia_binary::Value, count: usize) -> Option<()> {
    let components = value.as_array().filter(|components| components.len() == count)?;
    for component in components {
        let mut v = live_f32(component, None)?;
        if v == 0.0 {
            v = 0.0;
        } else if v.is_nan() {
            v = f32::NAN;
        }
        out.extend_from_slice(&v.to_le_bytes());
    }
    Some(())
}

/// Write the canonical C# `default(T)` wire encoding for one aggregate leaf.
fn write_default_scalar(out: &mut Vec<u8>, tag: u8) -> Option<()> {
    match tag {
        DYNAMIC_TAG_BOOL | DYNAMIC_TAG_U8 | DYNAMIC_TAG_I8 => out.push(0),
        DYNAMIC_TAG_I16 | DYNAMIC_TAG_U16 | DYNAMIC_TAG_CHAR => out.extend_from_slice(&[0u8; 2]),
        DYNAMIC_TAG_F32 | DYNAMIC_TAG_I32 | DYNAMIC_TAG_U32 => out.extend_from_slice(&[0u8; 4]),
        DYNAMIC_TAG_F64 | DYNAMIC_TAG_I64 | DYNAMIC_TAG_U64 | DYNAMIC_TAG_VECTOR2 | FIELD_TAG_REFERENCE_RID => {
            out.extend_from_slice(&[0u8; 8]);
        }
        DYNAMIC_TAG_VECTOR3 => out.extend_from_slice(&[0u8; 12]),
        DYNAMIC_TAG_VECTOR4 | DYNAMIC_TAG_QUATERNION | FIELD_TAG_ASSET_REF | FIELD_TAG_NODE_REF => {
            out.extend_from_slice(&[0u8; 16]);
        }
        DYNAMIC_TAG_STRING => write_i32(out, -1),
        _ => return None,
    }
    Some(())
}

/// Flatten a live aggregate table (literal dotted keys and/or nested tables)
/// into dotted leaf paths, keeping null-marker tables as leaves and allowing
/// removed keys that the reloaded layout no longer lists.
fn flatten_live_aggregate_table<'a>(
    table: &'a acacia_binary::Table,
    prefix: &str,
    leaves: &mut BTreeMap<String, &'a acacia_binary::Value>,
) -> Option<()> {
    for (name, value) in table {
        if name.is_empty() {
            return None;
        }
        let path = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}.{name}")
        };
        if let Some(sub) = value.as_table()
            && !is_null_value(value)
        {
            flatten_live_aggregate_table(sub, &path, leaves)?;
        } else if leaves.insert(path, value).is_some() {
            return None;
        }
    }
    Some(())
}

fn find_live_leaf_value<'a>(
    leaves: &BTreeMap<String, &'a acacia_binary::Value>,
    leaf: &AggregateLeaf,
) -> Option<&'a acacia_binary::Value> {
    leaves.get(leaf.path.as_str()).copied().or_else(|| {
        leaf.former_names
            .iter()
            .find_map(|former| leaves.get(former.as_str()).copied())
    })
}

fn find_old_aggregate_leaf<'a>(
    old_leaves: &'a [LiveAggregateLeafType],
    new_leaf: &AggregateLeaf,
) -> Option<&'a LiveAggregateLeafType> {
    old_leaves.iter().find(|old| old.path == new_leaf.path).or_else(|| {
        new_leaf
            .former_names
            .iter()
            .find_map(|former| old_leaves.iter().find(|old| old.path == *former))
    })
}

fn leaf_type_display_name(tag: u8, reference_contract: Option<&str>) -> String {
    if tag == FIELD_TAG_REFERENCE_RID {
        return match reference_contract {
            Some(contract) => format!("[Reference] {contract}"),
            None => "[Reference]".to_owned(),
        };
    }
    scalar_tag_name(tag).to_owned()
}
