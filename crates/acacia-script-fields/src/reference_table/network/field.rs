use crate::field_map::{SerializedTypeOwnerKind, validate_dynamic_field_payload};

use super::super::payload::{
    canonicalize_remapped_set, detached_dynamic_rid_offsets, fixed_field_wire_size, remap_rid_at,
};
use super::super::schema_types::ReferenceSchema;
use super::super::table_tail::ReferenceTableError;
use super::super::types::ReferenceId;
use super::errors::ReferenceFieldRemapError;

pub(super) const DETACHED_GRAPH_MAGIC: [u8; 4] = *b"ACRG";
pub(super) const DETACHED_GRAPH_VERSION: u16 = 0;
pub(super) const DETACHED_GRAPH_MINIMUM_NODE_BYTES: usize = 24;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ReferenceFieldStorage {
    Fixed,
    Dynamic,
}

impl ReferenceSchema {
    pub fn remap_reference_field_payload(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        field_name: &str,
        storage: ReferenceFieldStorage,
        bytes: &[u8],
        mut remap: impl FnMut(ReferenceId) -> Result<ReferenceId, ReferenceTableError>,
    ) -> Result<Vec<u8>, ReferenceFieldRemapError> {
        self.ensure_valid()?;
        let layout =
            self.owner_layout(owner_kind, owner_type_id)
                .ok_or(ReferenceTableError::UnknownSerializedType {
                    owner_kind,
                    owner_type_id,
                })?;
        let canonical_owner_type_id = layout.type_id;
        match storage {
            ReferenceFieldStorage::Fixed => {
                let Some(field) = layout.fields.iter().find(|field| field.name == field_name) else {
                    if layout.dynamic_fields.iter().any(|field| field.name == field_name) {
                        return Err(ReferenceFieldRemapError::StorageMismatch {
                            owner_kind,
                            owner_type_id: canonical_owner_type_id,
                            field_name: field_name.to_owned(),
                            expected: ReferenceFieldStorage::Dynamic,
                            actual: storage,
                        });
                    }
                    return Err(ReferenceFieldRemapError::UnknownField {
                        owner_kind,
                        owner_type_id: canonical_owner_type_id,
                        field_name: field_name.to_owned(),
                    });
                };
                if field.type_tag != crate::field_map::FIELD_TAG_REFERENCE_RID {
                    return Err(ReferenceFieldRemapError::NoReferenceSlots {
                        owner_kind,
                        owner_type_id: canonical_owner_type_id,
                        field_name: field_name.to_owned(),
                        storage,
                    });
                }
                let expected = fixed_field_wire_size(field.type_tag).ok_or_else(|| {
                    ReferenceTableError::InvalidSchema(format!(
                        "{owner_kind:?} type {canonical_owner_type_id:#018x} field {field_name:?} has unsupported fixed tag {}",
                        field.type_tag
                    ))
                })?;
                if bytes.len() != expected {
                    return Err(ReferenceFieldRemapError::PayloadSize {
                        owner_kind,
                        owner_type_id: canonical_owner_type_id,
                        field_name: field_name.to_owned(),
                        expected,
                        actual: bytes.len(),
                    });
                }
                let mut remapped = bytes.to_vec();
                remap_rid_at(&mut remapped, 0, &mut |raw| remap(ReferenceId::new(raw)?))?;
                Ok(remapped)
            }
            ReferenceFieldStorage::Dynamic => {
                let Some(field) = layout.dynamic_fields.iter().find(|field| field.name == field_name) else {
                    if layout.fields.iter().any(|field| field.name == field_name) {
                        return Err(ReferenceFieldRemapError::StorageMismatch {
                            owner_kind,
                            owner_type_id: canonical_owner_type_id,
                            field_name: field_name.to_owned(),
                            expected: ReferenceFieldStorage::Fixed,
                            actual: storage,
                        });
                    }
                    return Err(ReferenceFieldRemapError::UnknownField {
                        owner_kind,
                        owner_type_id: canonical_owner_type_id,
                        field_name: field_name.to_owned(),
                    });
                };
                if !field.contains_reference_rid() {
                    return Err(ReferenceFieldRemapError::NoReferenceSlots {
                        owner_kind,
                        owner_type_id: canonical_owner_type_id,
                        field_name: field_name.to_owned(),
                        storage,
                    });
                }
                if !validate_dynamic_field_payload(bytes, field) {
                    return Err(ReferenceTableError::InvalidDynamicPayload {
                        owner_kind,
                        owner_type_id: canonical_owner_type_id,
                        field_name: field_name.to_owned(),
                    }
                    .into());
                }
                let mut remapped = bytes.to_vec();
                let offsets = detached_dynamic_rid_offsets(owner_kind, canonical_owner_type_id, field, &remapped)?;
                for offset in offsets {
                    remap_rid_at(&mut remapped, offset, &mut |raw| remap(ReferenceId::new(raw)?))?;
                }
                canonicalize_remapped_set(field, &mut remapped)?;
                if !validate_dynamic_field_payload(&remapped, field) {
                    return Err(ReferenceTableError::InvalidDynamicPayload {
                        owner_kind,
                        owner_type_id: canonical_owner_type_id,
                        field_name: field_name.to_owned(),
                    }
                    .into());
                }
                Ok(remapped)
            }
        }
    }
}
