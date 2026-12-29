//! In-memory old field types and live-reload field conversion for running
//! scripts whose layout or field types changed between reloads.

use std::collections::BTreeMap;
use std::fmt;

use crate::{ReferenceId, ScriptReferenceTable};

use super::cursor::write_i32;
use super::dynamic_field::aggregate::flatten_aggregate_table;
use super::dynamic_field::scalar::{write_dynamic_ref, write_dynamic_string};
use super::dynamic_field::validation::normalize_collection_payload;
use super::dynamic_field::{dictionary_row_values, is_null_value};
use super::fixed_blob::{FixedBlobApplyError, field_value, write_strict};
use super::hash_collection::HashCollectionSpec;
use super::resource::FieldMapResource;
use super::types::{
    AggregateLeaf, DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_BOOL, DYNAMIC_TAG_CHAR, DYNAMIC_TAG_F32, DYNAMIC_TAG_F64,
    DYNAMIC_TAG_I8, DYNAMIC_TAG_I16, DYNAMIC_TAG_I32, DYNAMIC_TAG_I64, DYNAMIC_TAG_QUATERNION, DYNAMIC_TAG_STRING,
    DYNAMIC_TAG_U8, DYNAMIC_TAG_U16, DYNAMIC_TAG_U32, DYNAMIC_TAG_U64, DYNAMIC_TAG_VECTOR2, DYNAMIC_TAG_VECTOR3,
    DYNAMIC_TAG_VECTOR4, DynamicFieldEntry, DynamicFieldKind, DynamicReferenceRole, FIELD_TAG_ASSET_REF,
    FIELD_TAG_NODE_REF, FIELD_TAG_REFERENCE_RID, FieldBlobEntry, FieldEntry, MAX_REFERENCE_RID, ReferenceFieldRole,
    SerializedTypeOwnerKind,
};

/// One flattened leaf inside an aggregate role recorded from a live script.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LiveAggregateLeafType {
    pub path: String,
    pub tag: u8,
    pub reference_contract: Option<String>,
}

/// The scalar or aggregate type of one live field or collection role.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LiveRoleType {
    pub tag: u8,
    pub reference_contract: Option<String>,
    pub aggregate_leaves: Vec<LiveAggregateLeafType>,
}

impl LiveRoleType {
    pub fn scalar(tag: u8) -> Self {
        Self {
            tag,
            reference_contract: None,
            aggregate_leaves: Vec::new(),
        }
    }

    pub fn reference(contract: Option<String>) -> Self {
        Self {
            tag: FIELD_TAG_REFERENCE_RID,
            reference_contract: contract,
            aggregate_leaves: Vec::new(),
        }
    }

    pub fn display_name(&self) -> String {
        if self.tag == FIELD_TAG_REFERENCE_RID {
            return match &self.reference_contract {
                Some(contract) => format!("[Reference] {contract}"),
                None => "[Reference]".to_owned(),
            };
        }
        scalar_tag_name(self.tag).to_owned()
    }
}

/// The previous type of one live script field, kept in memory across reloads.
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum LiveFieldType {
    Scalar(LiveRoleType),
    Array(LiveRoleType),
    List(LiveRoleType),
    Set(LiveRoleType),
    Dictionary { key: LiveRoleType, value: LiveRoleType },
}

impl LiveFieldType {
    pub fn scalar(tag: u8) -> Self {
        Self::Scalar(LiveRoleType::scalar(tag))
    }

    pub fn display_name(&self) -> String {
        match self {
            Self::Scalar(role) => role.display_name(),
            Self::Array(element) => format!("{}[]", element.display_name()),
            Self::List(element) => format!("List<{}>", element.display_name()),
            Self::Set(element) => format!("HashSet<{}>", element.display_name()),
            Self::Dictionary { key, value } => {
                format!("Dictionary<{}, {}>", key.display_name(), value.display_name())
            }
        }
    }
}

impl fmt::Display for LiveFieldType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.display_name())
    }
}

/// In-memory map from field name to its previous type for one live script.
#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct LiveScriptFieldTypes {
    fields: BTreeMap<String, LiveFieldType>,
}

impl LiveScriptFieldTypes {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_iter_fields(iter: impl IntoIterator<Item = (String, LiveFieldType)>) -> Self {
        Self {
            fields: iter.into_iter().collect(),
        }
    }

    pub fn insert(&mut self, name: String, field_type: LiveFieldType) {
        self.fields.insert(name, field_type);
    }

    pub fn get(&self, name: &str) -> Option<&LiveFieldType> {
        self.fields.get(name)
    }

    pub fn get_for_field(&self, name: &str, former_names: &[String]) -> Option<&LiveFieldType> {
        self.fields
            .get(name)
            .or_else(|| former_names.iter().find_map(|former| self.fields.get(former)))
    }

    pub fn is_empty(&self) -> bool {
        self.fields.is_empty()
    }

    pub fn len(&self) -> usize {
        self.fields.len()
    }
}

/// One live field whose previous value could not convert to its reloaded type
/// and therefore kept the new declaration initializer.
#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LiveFieldFallback {
    pub field: String,
    pub from_type: String,
    pub to_type: String,
}

impl FieldMapResource {
    /// The canonical field types of `type_id`, kept in memory with a live
    /// script's field record across a reload.
    pub fn live_field_types_for_script(&self, type_id: u64) -> Option<LiveScriptFieldTypes> {
        let entry = self.get_by_id(type_id)?;
        Some(live_field_types_for_entry(self, entry))
    }

    /// The canonical field types of the script `name`, kept in memory across a
    /// reload.
    pub fn live_field_types_for_script_name(&self, name: &str) -> Option<LiveScriptFieldTypes> {
        let entry = self.get_by_name(name)?;
        Some(live_field_types_for_entry(self, entry))
    }
}

fn live_field_types_for_entry(field_map: &FieldMapResource, entry: &FieldBlobEntry) -> LiveScriptFieldTypes {
    let mut fields = BTreeMap::new();
    for field in &entry.fields {
        fields.insert(
            field.name.clone(),
            LiveFieldType::Scalar(fixed_field_role_type(field_map, entry.type_id, field)),
        );
    }
    for field in &entry.dynamic_fields {
        fields.insert(
            field.name.clone(),
            dynamic_field_live_type(field_map, entry.type_id, field),
        );
    }
    LiveScriptFieldTypes { fields }
}

fn fixed_field_role_type(field_map: &FieldMapResource, owner_type_id: u64, field: &FieldEntry) -> LiveRoleType {
    let contract = (field.type_tag == FIELD_TAG_REFERENCE_RID)
        .then(|| script_reference_contract(field_map, owner_type_id, &field.name, &ReferenceFieldRole::Fixed));
    LiveRoleType {
        tag: field.type_tag,
        reference_contract: contract.flatten(),
        aggregate_leaves: Vec::new(),
    }
}

fn dynamic_field_live_type(
    field_map: &FieldMapResource,
    owner_type_id: u64,
    field: &DynamicFieldEntry,
) -> LiveFieldType {
    match field.kind {
        DynamicFieldKind::Scalar => LiveFieldType::Scalar(dynamic_role_type(
            field_map,
            owner_type_id,
            &field.name,
            DynamicReferenceRole::Value,
            field.value_tag,
            &field.value_layout,
        )),
        DynamicFieldKind::Array => LiveFieldType::Array(dynamic_role_type(
            field_map,
            owner_type_id,
            &field.name,
            DynamicReferenceRole::Element,
            field.element_tag,
            &field.element_layout,
        )),
        DynamicFieldKind::List => LiveFieldType::List(dynamic_role_type(
            field_map,
            owner_type_id,
            &field.name,
            DynamicReferenceRole::Element,
            field.element_tag,
            &field.element_layout,
        )),
        DynamicFieldKind::Set => LiveFieldType::Set(dynamic_role_type(
            field_map,
            owner_type_id,
            &field.name,
            DynamicReferenceRole::Element,
            field.element_tag,
            &field.element_layout,
        )),
        DynamicFieldKind::Dictionary => LiveFieldType::Dictionary {
            key: dynamic_role_type(
                field_map,
                owner_type_id,
                &field.name,
                DynamicReferenceRole::Element,
                field.key_tag,
                &field.key_layout,
            ),
            value: dynamic_role_type(
                field_map,
                owner_type_id,
                &field.name,
                DynamicReferenceRole::Value,
                field.value_tag,
                &field.value_layout,
            ),
        },
    }
}

fn dynamic_role_type(
    field_map: &FieldMapResource,
    owner_type_id: u64,
    field_name: &str,
    role: DynamicReferenceRole,
    tag: u8,
    layout: &[AggregateLeaf],
) -> LiveRoleType {
    let reference_contract = if tag == FIELD_TAG_REFERENCE_RID {
        script_reference_contract(
            field_map,
            owner_type_id,
            field_name,
            &ReferenceFieldRole::Dynamic {
                role,
                aggregate_path: None,
            },
        )
    } else {
        None
    };
    let aggregate_leaves = if tag == DYNAMIC_TAG_AGGREGATE {
        layout
            .iter()
            .map(|leaf| {
                let contract = if leaf.tag == FIELD_TAG_REFERENCE_RID {
                    script_reference_contract(
                        field_map,
                        owner_type_id,
                        field_name,
                        &ReferenceFieldRole::Dynamic {
                            role,
                            aggregate_path: Some(leaf.path.clone()),
                        },
                    )
                } else {
                    None
                };
                LiveAggregateLeafType {
                    path: leaf.path.clone(),
                    tag: leaf.tag,
                    reference_contract: contract,
                }
            })
            .collect()
    } else {
        Vec::new()
    };
    LiveRoleType {
        tag,
        reference_contract,
        aggregate_leaves,
    }
}

fn script_reference_contract(
    field_map: &FieldMapResource,
    owner_type_id: u64,
    field_name: &str,
    role: &ReferenceFieldRole,
) -> Option<String> {
    let binding = field_map.reference_bindings().iter().find(|binding| {
        binding.owner_kind == SerializedTypeOwnerKind::Script
            && binding.owner_type_id == owner_type_id
            && binding.field_name == field_name
            && &binding.role == role
    })?;
    field_map
        .reference_contract_by_id(binding.contract_id)
        .map(|contract| contract.declared_type.clone())
}

/// Overlay live script fields onto a default-initialized fixed blob, keeping
/// every value that converts cleanly and leaving the initializer for any field
/// whose value cannot convert. Structural layout errors still fail.
pub fn apply_live_value_table_to_blob(
    table: &acacia_binary::Table,
    entry: &FieldBlobEntry,
    field_map: &FieldMapResource,
    old_types: &LiveScriptFieldTypes,
    reference_table: Option<&ScriptReferenceTable>,
    blob: &mut [u8],
) -> Result<Vec<LiveFieldFallback>, FixedBlobApplyError> {
    let mut fallbacks = Vec::new();
    for field in &entry.fields {
        let Some(value) = field_value(table, &field.name) else {
            continue;
        };
        let old_type = old_types.get_for_field(&field.name, &field.former_names);
        let new_type = LiveFieldType::Scalar(fixed_field_role_type(field_map, entry.type_id, field));
        match encode_live_fixed_field(value, field, field_map, entry.type_id, old_type, reference_table)? {
            Some((bytes, len)) => write_strict(blob, field.ecs_offset as usize, &bytes[..len], field)?,
            None => fallbacks.push(LiveFieldFallback {
                field: field.name.clone(),
                from_type: old_type
                    .map(LiveFieldType::display_name)
                    .unwrap_or_else(|| value_type_name(value).to_owned()),
                to_type: new_type.display_name(),
            }),
        }
    }
    Ok(fallbacks)
}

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
    encode_live_dynamic_field(
        value,
        field,
        field_map,
        owner_type_id,
        old_type,
        &new_type,
        reference_table,
    )
    .ok_or_else(|| LiveFieldFallback {
        field: field.name.clone(),
        from_type: old_type
            .map(LiveFieldType::display_name)
            .unwrap_or_else(|| value_type_name(value).to_owned()),
        to_type: new_type.display_name(),
    })
}

fn encode_live_fixed_field(
    value: &acacia_binary::Value,
    field: &FieldEntry,
    field_map: &FieldMapResource,
    owner_type_id: u64,
    old_type: Option<&LiveFieldType>,
    reference_table: Option<&ScriptReferenceTable>,
) -> Result<Option<([u8; 16], usize)>, FixedBlobApplyError> {
    let old_tag = match old_type {
        Some(LiveFieldType::Scalar(role)) => {
            if !scalar_tags_compatible(role.tag, field.type_tag) {
                return Ok(None);
            }
            Some(role.tag)
        }
        Some(_) => return Ok(None),
        None => None,
    };

    let mut out = [0u8; 16];
    let len = match field.type_tag {
        DYNAMIC_TAG_F32 => {
            let Some(v) = live_f32(value, old_tag) else {
                return Ok(None);
            };
            out[..4].copy_from_slice(&v.to_le_bytes());
            4
        }
        DYNAMIC_TAG_I32 => {
            let Some(v) = value.as_integer().and_then(|v| i32::try_from(v).ok()) else {
                return Ok(None);
            };
            out[..4].copy_from_slice(&v.to_le_bytes());
            4
        }
        DYNAMIC_TAG_BOOL => {
            let Some(v) = value.as_bool() else {
                return Ok(None);
            };
            out[0] = u8::from(v);
            1
        }
        DYNAMIC_TAG_F64 => {
            let Some(v) = live_f64(value, old_tag) else {
                return Ok(None);
            };
            out[..8].copy_from_slice(&v.to_le_bytes());
            8
        }
        DYNAMIC_TAG_I64 => {
            let Some(v) = value.as_integer() else {
                return Ok(None);
            };
            out[..8].copy_from_slice(&v.to_le_bytes());
            8
        }
        DYNAMIC_TAG_I16 => {
            let Some(v) = value.as_integer().and_then(|v| i16::try_from(v).ok()) else {
                return Ok(None);
            };
            out[..2].copy_from_slice(&v.to_le_bytes());
            2
        }
        DYNAMIC_TAG_U32 => {
            let Some(v) = value.as_integer().and_then(|v| u32::try_from(v).ok()) else {
                return Ok(None);
            };
            out[..4].copy_from_slice(&v.to_le_bytes());
            4
        }
        DYNAMIC_TAG_U64 => {
            let Some(v) = live_u64(value, old_tag) else {
                return Ok(None);
            };
            out[..8].copy_from_slice(&v.to_le_bytes());
            8
        }
        DYNAMIC_TAG_VECTOR2 => {
            let Some(len) = encode_live_vector(value, 2, &mut out) else {
                return Ok(None);
            };
            len
        }
        DYNAMIC_TAG_VECTOR3 => {
            let Some(len) = encode_live_vector(value, 3, &mut out) else {
                return Ok(None);
            };
            len
        }
        DYNAMIC_TAG_VECTOR4 | DYNAMIC_TAG_QUATERNION => {
            let Some(len) = encode_live_vector(value, 4, &mut out) else {
                return Ok(None);
            };
            len
        }
        DYNAMIC_TAG_U8 => {
            let Some(v) = value.as_integer().and_then(|v| u8::try_from(v).ok()) else {
                return Ok(None);
            };
            out[0] = v;
            1
        }
        DYNAMIC_TAG_I8 => {
            let Some(v) = value.as_integer().and_then(|v| i8::try_from(v).ok()) else {
                return Ok(None);
            };
            out[..1].copy_from_slice(&v.to_le_bytes());
            1
        }
        DYNAMIC_TAG_U16 | DYNAMIC_TAG_CHAR => {
            let Some(v) = value.as_integer().and_then(|v| u16::try_from(v).ok()) else {
                return Ok(None);
            };
            out[..2].copy_from_slice(&v.to_le_bytes());
            2
        }
        FIELD_TAG_ASSET_REF | FIELD_TAG_NODE_REF => {
            let Some(text) = value.as_str() else {
                return Ok(None);
            };
            if !text.is_empty() {
                let Ok(uuid) = uuid::Uuid::parse_str(text) else {
                    return Ok(None);
                };
                out[..16].copy_from_slice(uuid.as_bytes());
            }
            16
        }
        FIELD_TAG_REFERENCE_RID => {
            let Some(rid) = value.as_integer().and_then(|v| u64::try_from(v).ok()) else {
                return Ok(None);
            };
            if !validate_live_reference_rid(
                rid,
                field_map,
                owner_type_id,
                &field.name,
                &ReferenceFieldRole::Fixed,
                reference_table,
            ) {
                return Ok(None);
            }
            out[..8].copy_from_slice(&rid.to_le_bytes());
            8
        }
        tag => {
            return Err(FixedBlobApplyError::UnsupportedTypeTag {
                field: field.name.clone(),
                tag,
            });
        }
    };
    Ok(Some((out, len)))
}

fn encode_live_vector(value: &acacia_binary::Value, components: usize, out: &mut [u8; 16]) -> Option<usize> {
    let values = value.as_array().filter(|values| values.len() == components)?;
    for (index, item) in values.iter().enumerate() {
        let component = live_f32(item, None)?;
        let start = index * 4;
        out[start..start + 4].copy_from_slice(&component.to_le_bytes());
    }
    Some(components * 4)
}

fn encode_live_dynamic_field(
    value: &acacia_binary::Value,
    field: &DynamicFieldEntry,
    field_map: &FieldMapResource,
    owner_type_id: u64,
    old_type: Option<&LiveFieldType>,
    new_type: &LiveFieldType,
    reference_table: Option<&ScriptReferenceTable>,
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
            write_live_dynamic_role(
                &mut bytes,
                field.value_tag,
                &field.value_layout,
                old_role,
                value,
                field_map,
                owner_type_id,
                &field.name,
                DynamicReferenceRole::Value,
                reference_table,
            )?;
        }
        (
            DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set,
            LiveFieldType::Array(new_role) | LiveFieldType::List(new_role) | LiveFieldType::Set(new_role),
        ) => {
            let old_role = match old_type {
                Some(LiveFieldType::Array(role) | LiveFieldType::List(role) | LiveFieldType::Set(role)) => Some(role),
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
                write_live_dynamic_role(
                    &mut bytes,
                    field.element_tag,
                    &field.element_layout,
                    old_role,
                    item,
                    field_map,
                    owner_type_id,
                    &field.name,
                    DynamicReferenceRole::Element,
                    reference_table,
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
                write_live_dynamic_role(
                    &mut bytes,
                    field.key_tag,
                    &field.key_layout,
                    old_key,
                    key,
                    field_map,
                    owner_type_id,
                    &field.name,
                    DynamicReferenceRole::Element,
                    reference_table,
                )?;
                write_live_dynamic_role(
                    &mut bytes,
                    field.value_tag,
                    &field.value_layout,
                    old_value,
                    val,
                    field_map,
                    owner_type_id,
                    &field.name,
                    DynamicReferenceRole::Value,
                    reference_table,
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

#[allow(clippy::too_many_arguments)]
fn write_live_dynamic_role(
    out: &mut Vec<u8>,
    tag: u8,
    layout: &[AggregateLeaf],
    old_role: Option<&LiveRoleType>,
    value: &acacia_binary::Value,
    field_map: &FieldMapResource,
    owner_type_id: u64,
    field_name: &str,
    role: DynamicReferenceRole,
    reference_table: Option<&ScriptReferenceTable>,
) -> Option<()> {
    if tag == DYNAMIC_TAG_AGGREGATE {
        return write_live_dynamic_aggregate(
            out,
            value,
            layout,
            old_role,
            field_map,
            owner_type_id,
            field_name,
            role,
            reference_table,
        );
    }
    layout.is_empty().then_some(())?;
    let old_tag = old_role.map(|r| r.tag);
    if let Some(old_tag) = old_tag
        && !scalar_tags_compatible(old_tag, tag)
    {
        return None;
    }
    write_live_dynamic_scalar(
        out,
        tag,
        old_tag,
        value,
        field_map,
        owner_type_id,
        field_name,
        ReferenceFieldRole::Dynamic {
            role,
            aggregate_path: None,
        },
        reference_table,
    )
}

#[allow(clippy::too_many_arguments)]
fn write_live_dynamic_aggregate(
    out: &mut Vec<u8>,
    value: &acacia_binary::Value,
    layout: &[AggregateLeaf],
    old_role: Option<&LiveRoleType>,
    field_map: &FieldMapResource,
    owner_type_id: u64,
    field_name: &str,
    role: DynamicReferenceRole,
    reference_table: Option<&ScriptReferenceTable>,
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
        write_live_dynamic_scalar(
            &mut body,
            leaf.tag,
            old_leaf_tag,
            *leaves.get(leaf.path.as_str())?,
            field_map,
            owner_type_id,
            field_name,
            ReferenceFieldRole::Dynamic {
                role,
                aggregate_path: Some(leaf.path.clone()),
            },
            reference_table,
        )?;
    }
    write_i32(out, i32::try_from(body.len()).ok()?);
    out.extend_from_slice(&body);
    Some(())
}

#[allow(clippy::too_many_arguments)]
fn write_live_dynamic_scalar(
    out: &mut Vec<u8>,
    tag: u8,
    old_tag: Option<u8>,
    value: &acacia_binary::Value,
    field_map: &FieldMapResource,
    owner_type_id: u64,
    field_name: &str,
    role: ReferenceFieldRole,
    reference_table: Option<&ScriptReferenceTable>,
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
            if !validate_live_reference_rid(rid, field_map, owner_type_id, field_name, &role, reference_table) {
                return None;
            }
            out.extend_from_slice(&rid.to_le_bytes());
        }
        _ => return None,
    }
    Some(())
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

fn validate_live_reference_rid(
    rid: u64,
    field_map: &FieldMapResource,
    owner_type_id: u64,
    field_name: &str,
    role: &ReferenceFieldRole,
    reference_table: Option<&ScriptReferenceTable>,
) -> bool {
    if rid > MAX_REFERENCE_RID {
        return false;
    }
    if rid == 0 {
        return true;
    }
    let Ok(target_rid) = ReferenceId::new(rid) else {
        return false;
    };
    let Some(table) = reference_table else {
        return false;
    };
    let Some(entry) = table.get(target_rid) else {
        return false;
    };
    let Some(binding) = field_map.reference_bindings().iter().find(|binding| {
        binding.owner_kind == SerializedTypeOwnerKind::Script
            && binding.owner_type_id == owner_type_id
            && binding.field_name == field_name
            && &binding.role == role
    }) else {
        return false;
    };
    let Some(contract) = field_map.reference_contract_by_id(binding.contract_id) else {
        return false;
    };
    contract
        .implementers
        .iter()
        .any(|implementer| implementer.type_id == entry.concrete_type_id())
}

fn is_integer_tag(tag: u8) -> bool {
    matches!(
        tag,
        DYNAMIC_TAG_I32
            | DYNAMIC_TAG_I64
            | DYNAMIC_TAG_I16
            | DYNAMIC_TAG_U32
            | DYNAMIC_TAG_U64
            | DYNAMIC_TAG_U8
            | DYNAMIC_TAG_I8
            | DYNAMIC_TAG_U16
            | DYNAMIC_TAG_CHAR
    )
}

fn is_float_tag(tag: u8) -> bool {
    matches!(tag, DYNAMIC_TAG_F32 | DYNAMIC_TAG_F64)
}

fn scalar_tags_compatible(old_tag: u8, new_tag: u8) -> bool {
    old_tag == new_tag
        || (is_integer_tag(old_tag) && (is_integer_tag(new_tag) || is_float_tag(new_tag)))
        || (is_float_tag(old_tag) && is_float_tag(new_tag))
        || matches!(
            (old_tag, new_tag),
            (DYNAMIC_TAG_VECTOR4, DYNAMIC_TAG_QUATERNION) | (DYNAMIC_TAG_QUATERNION, DYNAMIC_TAG_VECTOR4)
        )
}

fn live_f32(value: &acacia_binary::Value, old_tag: Option<u8>) -> Option<f32> {
    if let Some(number) = value.as_float() {
        let narrowed = number as f32;
        return (narrowed.is_finite() || !number.is_finite()).then_some(narrowed);
    }
    if let Some(integer) = value.as_integer() {
        return Some(integer as f32);
    }
    if matches!(old_tag, Some(DYNAMIC_TAG_U64)) {
        return acacia_binary::value_to_u64(value).map(|v| v as f32);
    }
    None
}

fn live_f64(value: &acacia_binary::Value, old_tag: Option<u8>) -> Option<f64> {
    if let Some(number) = value.as_float() {
        return Some(number);
    }
    if let Some(integer) = value.as_integer() {
        return Some(integer as f64);
    }
    if matches!(old_tag, Some(DYNAMIC_TAG_U64)) {
        return acacia_binary::value_to_u64(value).map(|v| v as f64);
    }
    None
}

fn live_u64(value: &acacia_binary::Value, old_tag: Option<u8>) -> Option<u64> {
    if matches!(old_tag, None | Some(DYNAMIC_TAG_U64)) {
        return acacia_binary::value_to_u64(value);
    }
    value.as_integer().and_then(|v| u64::try_from(v).ok())
}

pub fn scalar_tag_name(tag: u8) -> &'static str {
    match tag {
        DYNAMIC_TAG_F32 => "float",
        DYNAMIC_TAG_I32 => "int",
        DYNAMIC_TAG_BOOL => "bool",
        DYNAMIC_TAG_F64 => "double",
        DYNAMIC_TAG_I64 => "long",
        DYNAMIC_TAG_I16 => "short",
        DYNAMIC_TAG_U32 => "uint",
        DYNAMIC_TAG_U64 => "ulong",
        DYNAMIC_TAG_VECTOR2 => "Vector2",
        DYNAMIC_TAG_VECTOR3 => "Vector3",
        DYNAMIC_TAG_VECTOR4 => "Vector4",
        DYNAMIC_TAG_QUATERNION => "Quaternion",
        DYNAMIC_TAG_U8 => "byte",
        DYNAMIC_TAG_STRING => "string",
        DYNAMIC_TAG_I8 => "sbyte",
        DYNAMIC_TAG_U16 => "ushort",
        DYNAMIC_TAG_CHAR => "char",
        FIELD_TAG_ASSET_REF => "AssetRef",
        FIELD_TAG_NODE_REF => "NodeRef",
        DYNAMIC_TAG_AGGREGATE => "struct",
        FIELD_TAG_REFERENCE_RID => "[Reference]",
        _ => "unknown",
    }
}

fn value_type_name(value: &acacia_binary::Value) -> &'static str {
    match value {
        acacia_binary::Value::String(_) => "string",
        acacia_binary::Value::Integer(_) => "int",
        acacia_binary::Value::Float(_) => "float",
        acacia_binary::Value::Boolean(_) => "bool",
        acacia_binary::Value::Datetime(_) => "datetime",
        acacia_binary::Value::Array(_) => "array",
        acacia_binary::Value::Table(_) => "table",
    }
}
