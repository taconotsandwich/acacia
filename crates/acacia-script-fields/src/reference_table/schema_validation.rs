use crate::field_map::{
    DYNAMIC_TAG_AGGREGATE, DynamicFieldKind, FIELD_TAG_REFERENCE_RID, ReferenceFieldRole, SerializedTypeOwnerKind,
    validate_dynamic_field_payload,
};

use super::mutation::{ReferenceMutationPatch, ReferenceMutationSource};
use super::payload::{
    canonicalize_remapped_set, detached_dynamic_rid_offsets, extract_dynamic_links, fixed_field_wire_size, remap_rid_at,
};
use super::schema_types::ReferenceSchema;
use super::table_tail::ReferenceTableError;
use super::types::{ReferenceEdgeSlot, ReferenceEdgeStorage, ReferenceId, ReferenceLink, ReferencePayload};
use super::utilities::validate_mutation_patch_order;

impl ReferenceSchema {
    pub(super) fn validate_owner_payload(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        payload: &ReferencePayload,
    ) -> Result<Vec<ReferenceLink>, ReferenceTableError> {
        self.validate_owner_payload_inner(owner_kind, owner_type_id, payload, true)
    }

    pub(super) fn validate_owner_payload_inner(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        payload: &ReferencePayload,
        require_all_dynamic: bool,
    ) -> Result<Vec<ReferenceLink>, ReferenceTableError> {
        self.ensure_valid()?;
        let layout =
            self.owner_layout(owner_kind, owner_type_id)
                .ok_or(ReferenceTableError::UnknownSerializedType {
                    owner_kind,
                    owner_type_id,
                })?;
        let canonical_owner_type_id = layout.type_id;
        let expected_fixed = usize::try_from(layout.blob_size).map_err(|_| {
            ReferenceTableError::InvalidSchema(format!(
                "{owner_kind:?} type {owner_type_id:#018x} fixed blob size is not addressable"
            ))
        })?;
        if payload.fixed.len() != expected_fixed {
            return Err(ReferenceTableError::FixedPayloadSize {
                owner_kind,
                owner_type_id,
                expected: expected_fixed,
                actual: payload.fixed.len(),
            });
        }

        for field_name in payload.dynamic.keys() {
            if !layout.dynamic_fields.iter().any(|field| field.name == *field_name) {
                return Err(ReferenceTableError::UnexpectedDynamicField {
                    owner_kind,
                    owner_type_id,
                    field_name: field_name.clone(),
                });
            }
        }

        let mut links = Vec::new();
        for field in &layout.fields {
            if field.type_tag != FIELD_TAG_REFERENCE_RID {
                continue;
            }
            let start = usize::from(field.ecs_offset);
            let end = start.checked_add(8).ok_or_else(|| {
                ReferenceTableError::InvalidSchema(format!("RID field {:?} offset overflows", field.name))
            })?;
            let bytes = payload.fixed.get(start..end).ok_or_else(|| {
                ReferenceTableError::InvalidSchema(format!("RID field {:?} lies outside its fixed blob", field.name))
            })?;
            let target =
                ReferenceId::new(u64::from_le_bytes(bytes.try_into().map_err(|_| {
                    ReferenceTableError::InvalidSchema("RID slot is not eight bytes".to_owned())
                })?))?;
            let (contract_id, _) = self.contract_for(
                owner_kind,
                canonical_owner_type_id,
                &field.name,
                ReferenceFieldRole::Fixed,
            )?;
            links.push(ReferenceLink {
                slot: ReferenceEdgeSlot::Fixed {
                    field: field.name.clone(),
                    offset: field.ecs_offset,
                },
                storage: ReferenceEdgeStorage::Direct,
                target,
                contract_id,
                byte_offset: start,
            });
        }

        for field in &layout.dynamic_fields {
            if field.kind == DynamicFieldKind::Dictionary
                && (field.key_tag == FIELD_TAG_REFERENCE_RID
                    || (field.key_tag == DYNAMIC_TAG_AGGREGATE
                        && field.key_layout.iter().any(|leaf| leaf.tag == FIELD_TAG_REFERENCE_RID)))
            {
                return Err(ReferenceTableError::InvalidSchema(format!(
                    "{owner_kind:?} type {owner_type_id:#018x} field {:?} contains a RID dictionary key",
                    field.name
                )));
            }
            let Some(bytes) = payload.dynamic.get(&field.name) else {
                if require_all_dynamic {
                    return Err(ReferenceTableError::MissingDynamicField {
                        owner_kind,
                        owner_type_id,
                        field_name: field.name.clone(),
                    });
                }
                continue;
            };
            if !validate_dynamic_field_payload(bytes, field) {
                return Err(ReferenceTableError::InvalidDynamicPayload {
                    owner_kind,
                    owner_type_id,
                    field_name: field.name.clone(),
                });
            }
            extract_dynamic_links(self, owner_kind, canonical_owner_type_id, field, bytes, &mut links)?;
        }

        Ok(links)
    }

    pub(super) fn canonical_owner_type_id(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
    ) -> Result<u64, ReferenceTableError> {
        self.owner_layout(owner_kind, owner_type_id)
            .map(|layout| layout.type_id)
            .ok_or(ReferenceTableError::UnknownSerializedType {
                owner_kind,
                owner_type_id,
            })
    }

    pub(super) fn apply_detached_patches(
        &self,
        source: ReferenceMutationSource,
        current: &ReferencePayload,
        patches: &[ReferenceMutationPatch],
        mut remap: impl FnMut(u64) -> Result<ReferenceId, ReferenceTableError>,
    ) -> Result<ReferencePayload, ReferenceTableError> {
        validate_mutation_patch_order(patches)?;
        let layout = self.owner_layout(source.owner_kind, source.owner_type_id).ok_or(
            ReferenceTableError::UnknownSerializedType {
                owner_kind: source.owner_kind,
                owner_type_id: source.owner_type_id,
            },
        )?;
        self.validate_owner_payload(source.owner_kind, source.owner_type_id, current)?;
        let mut next = current.clone();

        for patch in patches {
            if let Some(field) = layout.fields.iter().find(|field| field.name == patch.field_name) {
                let width = fixed_field_wire_size(field.type_tag).ok_or_else(|| {
                    ReferenceTableError::InvalidSchema(format!(
                        "{owner_kind:?} type {owner_type_id:#018x} field {field_name:?} has unsupported fixed tag {tag}",
                        owner_kind = source.owner_kind,
                        owner_type_id = source.owner_type_id,
                        field_name = patch.field_name,
                        tag = field.type_tag,
                    ))
                })?;
                if patch.expected.len() != width || patch.replacement.len() != width {
                    return Err(ReferenceTableError::MutationPatchSize {
                        field_name: patch.field_name.clone(),
                        expected: width,
                        previous: patch.expected.len(),
                        replacement: patch.replacement.len(),
                    });
                }
                let start = usize::from(field.ecs_offset);
                let end = start
                    .checked_add(width)
                    .ok_or(ReferenceTableError::MalformedReferencePayload)?;
                let previous = current.fixed.get(start..end).ok_or_else(|| {
                    ReferenceTableError::InvalidSchema(format!(
                        "fixed field {:?} lies outside its owner payload",
                        field.name
                    ))
                })?;
                if previous != patch.expected {
                    return Err(ReferenceTableError::MutationPatchStale {
                        field_name: patch.field_name.clone(),
                    });
                }
                let mut replacement = patch.replacement.clone();
                if field.type_tag == FIELD_TAG_REFERENCE_RID {
                    remap_rid_at(&mut replacement, 0, &mut remap)?;
                }
                next.fixed[start..end].copy_from_slice(&replacement);
                continue;
            }

            if let Some(field) = layout
                .dynamic_fields
                .iter()
                .find(|field| field.name == patch.field_name)
            {
                let previous =
                    current
                        .dynamic
                        .get(&field.name)
                        .ok_or_else(|| ReferenceTableError::MissingDynamicField {
                            owner_kind: source.owner_kind,
                            owner_type_id: source.owner_type_id,
                            field_name: field.name.clone(),
                        })?;
                if previous != &patch.expected {
                    return Err(ReferenceTableError::MutationPatchStale {
                        field_name: patch.field_name.clone(),
                    });
                }
                let mut replacement = patch.replacement.clone();
                let offsets = detached_dynamic_rid_offsets(source.owner_kind, layout.type_id, field, &replacement)?;
                for offset in offsets {
                    remap_rid_at(&mut replacement, offset, &mut remap)?;
                }
                canonicalize_remapped_set(field, &mut replacement)?;
                next.dynamic.insert(field.name.clone(), replacement);
                continue;
            }

            return Err(ReferenceTableError::UnknownMutationField {
                owner_kind: source.owner_kind,
                owner_type_id: source.owner_type_id,
                field_name: patch.field_name.clone(),
            });
        }

        self.validate_owner_payload(source.owner_kind, source.owner_type_id, &next)?;
        Ok(next)
    }

    pub(super) fn restore_patches(
        &self,
        source: ReferenceMutationSource,
        current: &ReferencePayload,
        patches: &[ReferenceMutationPatch],
        mut remap: impl FnMut(u64) -> Result<ReferenceId, ReferenceTableError>,
    ) -> Result<ReferencePayload, ReferenceTableError> {
        validate_mutation_patch_order(patches)?;
        let layout = self.owner_layout(source.owner_kind, source.owner_type_id).ok_or(
            ReferenceTableError::UnknownSerializedType {
                owner_kind: source.owner_kind,
                owner_type_id: source.owner_type_id,
            },
        )?;
        self.validate_owner_payload(source.owner_kind, source.owner_type_id, current)?;
        let mut restored = current.clone();

        for patch in patches {
            if let Some(field) = layout.fields.iter().find(|field| field.name == patch.field_name) {
                let width = fixed_field_wire_size(field.type_tag).ok_or_else(|| {
                    ReferenceTableError::InvalidSchema(format!(
                        "unsupported fixed tag {} for field {:?}",
                        field.type_tag, field.name
                    ))
                })?;
                if patch.expected.len() != width || patch.replacement.len() != width {
                    return Err(ReferenceTableError::MutationPatchSize {
                        field_name: patch.field_name.clone(),
                        expected: width,
                        previous: patch.expected.len(),
                        replacement: patch.replacement.len(),
                    });
                }
                let start = usize::from(field.ecs_offset);
                let end = start
                    .checked_add(width)
                    .ok_or(ReferenceTableError::MalformedReferencePayload)?;
                let current_bytes = current.fixed.get(start..end).ok_or_else(|| {
                    ReferenceTableError::InvalidSchema(format!(
                        "fixed field {:?} lies outside its owner payload",
                        field.name
                    ))
                })?;
                let mut committed = patch.replacement.clone();
                if field.type_tag == FIELD_TAG_REFERENCE_RID {
                    remap_rid_at(&mut committed, 0, &mut remap)?;
                }
                if current_bytes != committed {
                    return Err(ReferenceTableError::MutationPatchChanged {
                        field_name: patch.field_name.clone(),
                    });
                }
                restored.fixed[start..end].copy_from_slice(&patch.expected);
                continue;
            }

            if let Some(field) = layout
                .dynamic_fields
                .iter()
                .find(|field| field.name == patch.field_name)
            {
                let current_bytes =
                    current
                        .dynamic
                        .get(&field.name)
                        .ok_or_else(|| ReferenceTableError::MissingDynamicField {
                            owner_kind: source.owner_kind,
                            owner_type_id: source.owner_type_id,
                            field_name: field.name.clone(),
                        })?;
                let mut committed = patch.replacement.clone();
                let offsets = detached_dynamic_rid_offsets(source.owner_kind, layout.type_id, field, &committed)?;
                for offset in offsets {
                    remap_rid_at(&mut committed, offset, &mut remap)?;
                }
                canonicalize_remapped_set(field, &mut committed)?;
                if current_bytes != &committed {
                    return Err(ReferenceTableError::MutationPatchChanged {
                        field_name: patch.field_name.clone(),
                    });
                }
                restored.dynamic.insert(field.name.clone(), patch.expected.clone());
                continue;
            }

            return Err(ReferenceTableError::UnknownMutationField {
                owner_kind: source.owner_kind,
                owner_type_id: source.owner_type_id,
                field_name: patch.field_name.clone(),
            });
        }

        self.validate_owner_payload(source.owner_kind, source.owner_type_id, &restored)?;
        Ok(restored)
    }

    pub(super) fn ensure_valid(&self) -> Result<(), ReferenceTableError> {
        match &self.build_error {
            Some(error) => Err(ReferenceTableError::InvalidSchema(error.clone())),
            None => Ok(()),
        }
    }
}
