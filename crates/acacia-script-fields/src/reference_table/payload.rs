use crate::field_map::{
    AggregateLeaf, DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_BOOL, DYNAMIC_TAG_CHAR, DYNAMIC_TAG_F32, DYNAMIC_TAG_F64,
    DYNAMIC_TAG_I8, DYNAMIC_TAG_I16, DYNAMIC_TAG_I32, DYNAMIC_TAG_I64, DYNAMIC_TAG_QUATERNION, DYNAMIC_TAG_STRING,
    DYNAMIC_TAG_U8, DYNAMIC_TAG_U16, DYNAMIC_TAG_U32, DYNAMIC_TAG_U64, DYNAMIC_TAG_VECTOR2, DYNAMIC_TAG_VECTOR3,
    DYNAMIC_TAG_VECTOR4, DynamicFieldEntry, DynamicFieldKind, DynamicReferenceRole, FIELD_TAG_ASSET_REF,
    FIELD_TAG_NODE_REF, FIELD_TAG_REFERENCE_RID, ReferenceFieldRole, SerializedTypeOwnerKind, array_get_element_slice,
};

use super::schema_types::ReferenceSchema;
use super::table_tail::ReferenceTableError;
use super::types::{ReferenceEdgeSlot, ReferenceEdgeStorage, ReferenceId, ReferenceLink};
use super::utilities::ReferenceByteCursor;

pub(super) fn extract_dynamic_links(
    schema: &ReferenceSchema,
    owner_kind: SerializedTypeOwnerKind,
    owner_type_id: u64,
    field: &DynamicFieldEntry,
    bytes: &[u8],
    links: &mut Vec<ReferenceLink>,
) -> Result<(), ReferenceTableError> {
    let mut cursor = ReferenceByteCursor::new(bytes);
    match field.kind {
        DynamicFieldKind::Scalar => parse_dynamic_role(
            &mut cursor,
            schema,
            owner_kind,
            owner_type_id,
            field,
            DynamicReferenceRole::Value,
            ReferenceEdgeStorage::Direct,
            None,
            field.value_tag,
            &field.value_layout,
            true,
            links,
        )?,
        DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set => {
            let storage = match field.kind {
                DynamicFieldKind::Array => ReferenceEdgeStorage::Array,
                DynamicFieldKind::List => ReferenceEdgeStorage::List,
                DynamicFieldKind::Set => ReferenceEdgeStorage::Set,
                _ => unreachable!(),
            };
            if let Some(count) = cursor.read_collection_count()? {
                for index in 0..count {
                    parse_dynamic_role(
                        &mut cursor,
                        schema,
                        owner_kind,
                        owner_type_id,
                        field,
                        DynamicReferenceRole::Element,
                        storage,
                        Some(index),
                        field.element_tag,
                        &field.element_layout,
                        true,
                        links,
                    )?;
                }
            }
        }
        DynamicFieldKind::Dictionary => {
            if let Some(count) = cursor.read_collection_count()? {
                for index in 0..count {
                    parse_dynamic_role(
                        &mut cursor,
                        schema,
                        owner_kind,
                        owner_type_id,
                        field,
                        DynamicReferenceRole::Element,
                        ReferenceEdgeStorage::DictionaryValue,
                        Some(index),
                        field.key_tag,
                        &field.key_layout,
                        false,
                        links,
                    )?;
                    parse_dynamic_role(
                        &mut cursor,
                        schema,
                        owner_kind,
                        owner_type_id,
                        field,
                        DynamicReferenceRole::Value,
                        ReferenceEdgeStorage::DictionaryValue,
                        Some(index),
                        field.value_tag,
                        &field.value_layout,
                        true,
                        links,
                    )?;
                }
            }
        }
    }
    if cursor.at_end() {
        Ok(())
    } else {
        Err(ReferenceTableError::InvalidDynamicPayload {
            owner_kind,
            owner_type_id,
            field_name: field.name.clone(),
        })
    }
}

#[allow(clippy::too_many_arguments)]
fn parse_dynamic_role(
    cursor: &mut ReferenceByteCursor<'_>,
    schema: &ReferenceSchema,
    owner_kind: SerializedTypeOwnerKind,
    owner_type_id: u64,
    field: &DynamicFieldEntry,
    role: DynamicReferenceRole,
    storage: ReferenceEdgeStorage,
    index: Option<u32>,
    tag: u8,
    layout: &[AggregateLeaf],
    allow_references: bool,
    links: &mut Vec<ReferenceLink>,
) -> Result<(), ReferenceTableError> {
    if tag != DYNAMIC_TAG_AGGREGATE {
        return parse_dynamic_scalar(
            cursor,
            schema,
            owner_kind,
            owner_type_id,
            field,
            role,
            storage,
            index,
            None,
            tag,
            allow_references,
            links,
        );
    }

    let body_len = cursor.read_nonnegative_i32()?;
    let body_end = cursor
        .position()
        .checked_add(body_len)
        .ok_or_else(|| invalid_dynamic(owner_kind, owner_type_id, field))?;
    if body_end > cursor.len() {
        return Err(invalid_dynamic(owner_kind, owner_type_id, field));
    }
    for leaf in layout {
        parse_dynamic_scalar(
            cursor,
            schema,
            owner_kind,
            owner_type_id,
            field,
            role,
            storage,
            index,
            Some(&leaf.path),
            leaf.tag,
            allow_references,
            links,
        )?;
    }
    if cursor.position() != body_end {
        return Err(invalid_dynamic(owner_kind, owner_type_id, field));
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn parse_dynamic_scalar(
    cursor: &mut ReferenceByteCursor<'_>,
    schema: &ReferenceSchema,
    owner_kind: SerializedTypeOwnerKind,
    owner_type_id: u64,
    field: &DynamicFieldEntry,
    role: DynamicReferenceRole,
    storage: ReferenceEdgeStorage,
    index: Option<u32>,
    aggregate_path: Option<&str>,
    tag: u8,
    allow_references: bool,
    links: &mut Vec<ReferenceLink>,
) -> Result<(), ReferenceTableError> {
    if tag == FIELD_TAG_REFERENCE_RID {
        if !allow_references {
            return Err(ReferenceTableError::InvalidSchema(format!(
                "{owner_kind:?} type {owner_type_id:#018x} field {:?} contains a RID dictionary key",
                field.name
            )));
        }
        let byte_offset = cursor.position();
        let target = ReferenceId::new(cursor.read_u64()?)?;
        let binding_role = ReferenceFieldRole::Dynamic {
            role,
            aggregate_path: aggregate_path.map(str::to_owned),
        };
        let (contract_id, _) = schema.contract_for(owner_kind, owner_type_id, &field.name, binding_role)?;
        links.push(ReferenceLink {
            slot: ReferenceEdgeSlot::Dynamic {
                field: field.name.clone(),
                index,
                aggregate_path: aggregate_path.map(str::to_owned),
            },
            storage,
            target,
            contract_id,
            byte_offset,
        });
        return Ok(());
    }

    let fixed_size = match tag {
        DYNAMIC_TAG_F32 | DYNAMIC_TAG_I32 | DYNAMIC_TAG_U32 => 4,
        DYNAMIC_TAG_BOOL | DYNAMIC_TAG_U8 | DYNAMIC_TAG_I8 => 1,
        DYNAMIC_TAG_F64 | DYNAMIC_TAG_I64 | DYNAMIC_TAG_U64 => 8,
        DYNAMIC_TAG_I16 | DYNAMIC_TAG_U16 | DYNAMIC_TAG_CHAR => 2,
        DYNAMIC_TAG_VECTOR2 => 8,
        DYNAMIC_TAG_VECTOR3 => 12,
        DYNAMIC_TAG_VECTOR4 | DYNAMIC_TAG_QUATERNION => 16,
        FIELD_TAG_ASSET_REF | FIELD_TAG_NODE_REF => 16,
        DYNAMIC_TAG_STRING => {
            let length = cursor.read_i32()?;
            if length == -1 {
                return Ok(());
            }
            if length < 0 {
                return Err(invalid_dynamic(owner_kind, owner_type_id, field));
            }
            usize::try_from(length).map_err(|_| invalid_dynamic(owner_kind, owner_type_id, field))?
        }
        _ => return Err(invalid_dynamic(owner_kind, owner_type_id, field)),
    };
    cursor.skip(fixed_size)
}

pub(super) fn canonicalize_remapped_set(
    field: &DynamicFieldEntry,
    bytes: &mut Vec<u8>,
) -> Result<(), ReferenceTableError> {
    if field.kind != DynamicFieldKind::Set || !field.contains_reference_rid() {
        return Ok(());
    }
    let count_bytes = bytes.get(..4).ok_or(ReferenceTableError::MalformedReferencePayload)?;
    let count = i32::from_le_bytes(
        count_bytes
            .try_into()
            .map_err(|_| ReferenceTableError::MalformedReferencePayload)?,
    );
    if count == -1 || count == 0 {
        return Ok(());
    }
    let count = usize::try_from(count).map_err(|_| ReferenceTableError::MalformedReferencePayload)?;
    let mut elements = Vec::with_capacity(count);
    for index in 0..count {
        let index = i32::try_from(index).map_err(|_| ReferenceTableError::MalformedReferencePayload)?;
        let element = array_get_element_slice(bytes, field.element_tag, index)
            .ok_or(ReferenceTableError::MalformedReferencePayload)?;
        elements.push(element.to_vec());
    }
    elements.sort();
    elements.dedup();
    let total = elements.iter().try_fold(4usize, |total, element| {
        total
            .checked_add(element.len())
            .ok_or(ReferenceTableError::MalformedReferencePayload)
    })?;
    let mut canonical = Vec::with_capacity(total);
    let canonical_count = i32::try_from(elements.len()).map_err(|_| ReferenceTableError::MalformedReferencePayload)?;
    canonical.extend_from_slice(&canonical_count.to_le_bytes());
    for element in elements {
        canonical.extend_from_slice(&element);
    }
    *bytes = canonical;
    Ok(())
}

pub(super) fn write_role_rid(
    payload: &mut [u8],
    offset: usize,
    bytes: &[u8; 8],
    owner_kind: SerializedTypeOwnerKind,
    owner_type_id: u64,
    slot: &ReferenceEdgeSlot,
) -> Result<(), ReferenceTableError> {
    let end = offset.checked_add(bytes.len()).ok_or_else(|| {
        ReferenceTableError::InvalidSchema(format!(
            "{owner_kind:?} type {owner_type_id:#018x} reference role {slot:?} offset overflows"
        ))
    })?;
    let destination = payload.get_mut(offset..end).ok_or_else(|| {
        ReferenceTableError::InvalidSchema(format!(
            "{owner_kind:?} type {owner_type_id:#018x} reference role {slot:?} lies outside its payload"
        ))
    })?;
    destination.copy_from_slice(bytes);
    Ok(())
}

pub(super) fn detached_dynamic_rid_offsets(
    owner_kind: SerializedTypeOwnerKind,
    owner_type_id: u64,
    field: &DynamicFieldEntry,
    bytes: &[u8],
) -> Result<Vec<usize>, ReferenceTableError> {
    let mut cursor = ReferenceByteCursor::new(bytes);
    let mut offsets = Vec::new();
    let context = DetachedDynamicFieldContext {
        owner_kind,
        owner_type_id,
        field,
    };
    match field.kind {
        DynamicFieldKind::Scalar => collect_detached_role_offsets(
            &mut cursor,
            context,
            field.value_tag,
            &field.value_layout,
            true,
            &mut offsets,
        )?,
        DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set => {
            if let Some(count) = cursor.read_collection_count()? {
                for _ in 0..count {
                    collect_detached_role_offsets(
                        &mut cursor,
                        context,
                        field.element_tag,
                        &field.element_layout,
                        true,
                        &mut offsets,
                    )?;
                }
            }
        }
        DynamicFieldKind::Dictionary => {
            if let Some(count) = cursor.read_collection_count()? {
                for _ in 0..count {
                    collect_detached_role_offsets(
                        &mut cursor,
                        context,
                        field.key_tag,
                        &field.key_layout,
                        false,
                        &mut offsets,
                    )?;
                    collect_detached_role_offsets(
                        &mut cursor,
                        context,
                        field.value_tag,
                        &field.value_layout,
                        true,
                        &mut offsets,
                    )?;
                }
            }
        }
    }
    if cursor.at_end() {
        Ok(offsets)
    } else {
        Err(invalid_dynamic(owner_kind, owner_type_id, field))
    }
}

#[derive(Clone, Copy)]
struct DetachedDynamicFieldContext<'a> {
    owner_kind: SerializedTypeOwnerKind,
    owner_type_id: u64,
    field: &'a DynamicFieldEntry,
}

fn collect_detached_role_offsets(
    cursor: &mut ReferenceByteCursor<'_>,
    context: DetachedDynamicFieldContext<'_>,
    tag: u8,
    layout: &[AggregateLeaf],
    allow_references: bool,
    offsets: &mut Vec<usize>,
) -> Result<(), ReferenceTableError> {
    if tag != DYNAMIC_TAG_AGGREGATE {
        return collect_detached_scalar_offset(
            cursor,
            context.owner_kind,
            context.owner_type_id,
            context.field,
            tag,
            allow_references,
            offsets,
        );
    }

    let body_len = cursor.read_nonnegative_i32()?;
    let body_end = cursor
        .position()
        .checked_add(body_len)
        .ok_or_else(|| invalid_dynamic(context.owner_kind, context.owner_type_id, context.field))?;
    if body_end > cursor.len() {
        return Err(invalid_dynamic(
            context.owner_kind,
            context.owner_type_id,
            context.field,
        ));
    }
    for leaf in layout {
        collect_detached_scalar_offset(
            cursor,
            context.owner_kind,
            context.owner_type_id,
            context.field,
            leaf.tag,
            allow_references,
            offsets,
        )?;
    }
    if cursor.position() != body_end {
        return Err(invalid_dynamic(
            context.owner_kind,
            context.owner_type_id,
            context.field,
        ));
    }
    Ok(())
}

fn collect_detached_scalar_offset(
    cursor: &mut ReferenceByteCursor<'_>,
    owner_kind: SerializedTypeOwnerKind,
    owner_type_id: u64,
    field: &DynamicFieldEntry,
    tag: u8,
    allow_references: bool,
    offsets: &mut Vec<usize>,
) -> Result<(), ReferenceTableError> {
    if tag == FIELD_TAG_REFERENCE_RID {
        if !allow_references {
            return Err(ReferenceTableError::InvalidSchema(format!(
                "{owner_kind:?} type {owner_type_id:#018x} field {:?} contains a RID dictionary key",
                field.name
            )));
        }
        offsets.push(cursor.position());
        cursor.skip(8)?;
        return Ok(());
    }

    let fixed_size = match tag {
        DYNAMIC_TAG_F32 | DYNAMIC_TAG_I32 | DYNAMIC_TAG_U32 => 4,
        DYNAMIC_TAG_BOOL | DYNAMIC_TAG_U8 | DYNAMIC_TAG_I8 => 1,
        DYNAMIC_TAG_F64 | DYNAMIC_TAG_I64 | DYNAMIC_TAG_U64 => 8,
        DYNAMIC_TAG_I16 | DYNAMIC_TAG_U16 | DYNAMIC_TAG_CHAR => 2,
        DYNAMIC_TAG_VECTOR2 => 8,
        DYNAMIC_TAG_VECTOR3 => 12,
        DYNAMIC_TAG_VECTOR4 | DYNAMIC_TAG_QUATERNION => 16,
        FIELD_TAG_ASSET_REF | FIELD_TAG_NODE_REF => 16,
        DYNAMIC_TAG_STRING => {
            let length = cursor.read_i32()?;
            if length == -1 {
                return Ok(());
            }
            if length < 0 {
                return Err(invalid_dynamic(owner_kind, owner_type_id, field));
            }
            usize::try_from(length).map_err(|_| invalid_dynamic(owner_kind, owner_type_id, field))?
        }
        _ => return Err(invalid_dynamic(owner_kind, owner_type_id, field)),
    };
    cursor.skip(fixed_size)
}

pub(super) fn remap_rid_at(
    bytes: &mut [u8],
    offset: usize,
    remap: &mut impl FnMut(u64) -> Result<ReferenceId, ReferenceTableError>,
) -> Result<(), ReferenceTableError> {
    let end = offset
        .checked_add(8)
        .ok_or(ReferenceTableError::MalformedReferencePayload)?;
    let slot = bytes
        .get_mut(offset..end)
        .ok_or(ReferenceTableError::MalformedReferencePayload)?;
    let raw = u64::from_le_bytes(
        slot.try_into()
            .map_err(|_| ReferenceTableError::MalformedReferencePayload)?,
    );
    slot.copy_from_slice(&remap(raw)?.value().to_le_bytes());
    Ok(())
}

fn invalid_dynamic(
    owner_kind: SerializedTypeOwnerKind,
    owner_type_id: u64,
    field: &DynamicFieldEntry,
) -> ReferenceTableError {
    ReferenceTableError::InvalidDynamicPayload {
        owner_kind,
        owner_type_id,
        field_name: field.name.clone(),
    }
}

pub(super) fn fixed_field_wire_size(tag: u8) -> Option<usize> {
    match tag {
        DYNAMIC_TAG_BOOL | DYNAMIC_TAG_U8 | DYNAMIC_TAG_I8 => Some(1),
        DYNAMIC_TAG_I16 | DYNAMIC_TAG_U16 | DYNAMIC_TAG_CHAR => Some(2),
        DYNAMIC_TAG_F32 | DYNAMIC_TAG_I32 | DYNAMIC_TAG_U32 => Some(4),
        DYNAMIC_TAG_F64 | DYNAMIC_TAG_I64 | DYNAMIC_TAG_U64 | FIELD_TAG_REFERENCE_RID => Some(8),
        DYNAMIC_TAG_VECTOR2 => Some(8),
        DYNAMIC_TAG_VECTOR3 => Some(12),
        DYNAMIC_TAG_VECTOR4 | DYNAMIC_TAG_QUATERNION => Some(16),
        FIELD_TAG_ASSET_REF | FIELD_TAG_NODE_REF => Some(16),
        _ => None,
    }
}
