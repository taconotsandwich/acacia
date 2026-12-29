//! Live-reload conversion for variable-size (dynamic) script fields.

use std::collections::BTreeMap;

use crate::ScriptReferenceTable;

use super::super::cursor::write_i32;
use super::super::dynamic_field::aggregate::flatten_aggregate_table;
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
    dynamic_field_live_type, live_f32, live_f64, live_u64, scalar_tags_compatible, validate_live_reference_rid,
    value_type_name,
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
        .ok_or_else(|| LiveFieldFallback {
            field: field.name.clone(),
            from_type: old_type
                .map(LiveFieldType::display_name)
                .unwrap_or_else(|| value_type_name(value).to_owned()),
            to_type: new_type.display_name(),
        })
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
    ) -> Option<Vec<u8>> {
        let mut bytes = Vec::new();
        match (field.kind, new_type) {
            (DynamicFieldKind::Scalar, LiveFieldType::Scalar(new_role)) => {
                let old_role = match old_type {
                    Some(LiveFieldType::Scalar(role)) => Some(role),
                    Some(_) => return None,
                    None => None,
                };
                if let Some(old_role) = old_role
                    && !live_role_compatible(old_role, new_role, &field.value_layout)
                {
                    return None;
                }
                self.write_role(
                    &mut bytes,
                    field.value_tag,
                    &field.value_layout,
                    old_role,
                    value,
                    DynamicReferenceRole::Value,
                )?;
            }
            (
                DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set,
                LiveFieldType::Array(new_role) | LiveFieldType::List(new_role) | LiveFieldType::Set(new_role),
            ) => {
                let old_role = match old_type {
                    Some(LiveFieldType::Array(role) | LiveFieldType::List(role) | LiveFieldType::Set(role)) => {
                        Some(role)
                    }
                    Some(_) => return None,
                    None => None,
                };
                if let Some(old_role) = old_role
                    && !live_role_compatible(old_role, new_role, &field.element_layout)
                {
                    return None;
                }
                if is_null_value(value) {
                    write_i32(&mut bytes, -1);
                    return Some(bytes);
                }
                let arr = value.as_array()?;
                write_i32(&mut bytes, i32::try_from(arr.len()).ok()?);
                for item in arr {
                    self.write_role(
                        &mut bytes,
                        field.element_tag,
                        &field.element_layout,
                        old_role,
                        item,
                        DynamicReferenceRole::Element,
                    )?;
                }
                if field.kind == DynamicFieldKind::Set {
                    return normalize_collection_payload(
                        bytes,
                        HashCollectionSpec::Set {
                            element_tag: field.element_tag,
                        },
                    );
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
                    Some(_) => return None,
                    None => (None, None),
                };
                if let Some(old_key) = old_key
                    && !live_role_compatible(old_key, new_key, &field.key_layout)
                {
                    return None;
                }
                if let Some(old_value) = old_value
                    && !live_role_compatible(old_value, new_value, &field.value_layout)
                {
                    return None;
                }
                if is_null_value(value) {
                    write_i32(&mut bytes, -1);
                    return Some(bytes);
                }
                let rows = value.as_array()?;
                write_i32(&mut bytes, i32::try_from(rows.len()).ok()?);
                for row in rows {
                    let (key, val) = dictionary_row_values(row)?;
                    self.write_role(
                        &mut bytes,
                        field.key_tag,
                        &field.key_layout,
                        old_key,
                        key,
                        DynamicReferenceRole::Element,
                    )?;
                    self.write_role(
                        &mut bytes,
                        field.value_tag,
                        &field.value_layout,
                        old_value,
                        val,
                        DynamicReferenceRole::Value,
                    )?;
                }
                return normalize_collection_payload(
                    bytes,
                    HashCollectionSpec::Dictionary {
                        key_tag: field.key_tag,
                        value_tag: field.value_tag,
                    },
                );
            }
            _ => return None,
        }
        Some(bytes)
    }

    fn write_role(
        &self,
        out: &mut Vec<u8>,
        tag: u8,
        layout: &[AggregateLeaf],
        old_role: Option<&LiveRoleType>,
        value: &acacia_binary::Value,
        role: DynamicReferenceRole,
    ) -> Option<()> {
        if tag == DYNAMIC_TAG_AGGREGATE {
            return self.write_aggregate(out, value, layout, old_role, role);
        }
        layout.is_empty().then_some(())?;
        let old_tag = old_role.map(|r| r.tag);
        if let Some(old_tag) = old_tag
            && !scalar_tags_compatible(old_tag, tag)
        {
            return None;
        }
        self.write_scalar(
            out,
            tag,
            old_tag,
            value,
            ReferenceFieldRole::Dynamic {
                role,
                aggregate_path: None,
            },
        )
    }

    fn write_aggregate(
        &self,
        out: &mut Vec<u8>,
        value: &acacia_binary::Value,
        layout: &[AggregateLeaf],
        old_role: Option<&LiveRoleType>,
        role: DynamicReferenceRole,
    ) -> Option<()> {
        if layout.is_empty() {
            return None;
        }
        let table = value.as_table()?;
        let mut leaves = BTreeMap::new();
        flatten_aggregate_table(table, "", layout, &mut leaves)?;
        if leaves.len() != layout.len() {
            return None;
        }

        let mut body = Vec::new();
        for leaf in layout {
            let old_leaf_tag = match old_role {
                Some(old_role) => {
                    let old_leaf = find_old_aggregate_leaf(&old_role.aggregate_leaves, leaf)?;
                    if !scalar_tags_compatible(old_leaf.tag, leaf.tag) {
                        return None;
                    }
                    Some(old_leaf.tag)
                }
                None => None,
            };
            self.write_scalar(
                &mut body,
                leaf.tag,
                old_leaf_tag,
                *leaves.get(leaf.path.as_str())?,
                ReferenceFieldRole::Dynamic {
                    role,
                    aggregate_path: Some(leaf.path.clone()),
                },
            )?;
        }
        write_i32(out, i32::try_from(body.len()).ok()?);
        out.extend_from_slice(&body);
        Some(())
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

fn live_role_compatible(old_role: &LiveRoleType, new_role: &LiveRoleType, new_layout: &[AggregateLeaf]) -> bool {
    if new_role.tag == DYNAMIC_TAG_AGGREGATE {
        if old_role.tag != DYNAMIC_TAG_AGGREGATE || old_role.aggregate_leaves.len() != new_layout.len() {
            return false;
        }
        return new_layout.iter().all(|leaf| {
            find_old_aggregate_leaf(&old_role.aggregate_leaves, leaf)
                .is_some_and(|old_leaf| scalar_tags_compatible(old_leaf.tag, leaf.tag))
        });
    }
    old_role.tag != DYNAMIC_TAG_AGGREGATE && scalar_tags_compatible(old_role.tag, new_role.tag)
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
