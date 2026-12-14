use std::collections::BTreeMap;

use crate::field_map::{
    DynamicFieldKind, FIELD_TAG_REFERENCE_RID, FieldBlobEntry, ReferenceFieldRole, SerializedTypeOwnerKind,
};

use super::GCHandle;
use super::mutation::{ReferenceEntry, build_dynamic_reference_indexes};
use super::payload::{canonicalize_remapped_set, detached_dynamic_rid_offsets, remap_rid_at};
use super::schema_types::{ReferenceBindingKey, ReferenceRoleContract, ReferenceSchema, ReferenceTypeLayout};
use super::table_tail::ReferenceTableError;
use super::types::{ReferenceEdgeSlot, ReferenceEdgeStorage, ReferenceId, ReferencePayload};

impl ReferenceSchema {
    pub(super) fn canonical_reference_type_id(&self, type_id: u64) -> Option<u64> {
        self.reference_layouts.contains_key(&type_id).then_some(type_id)
    }

    pub(super) fn reference_layout(&self, type_id: u64) -> Option<&ReferenceTypeLayout> {
        let canonical_type_id = self.canonical_reference_type_id(type_id)?;
        self.reference_layouts.get(&canonical_type_id)
    }

    pub(super) fn owner_layout(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
    ) -> Option<&FieldBlobEntry> {
        self.owner_layouts.get(&(owner_kind, owner_type_id))
    }

    pub(super) fn contract_for(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        field_name: &str,
        role: ReferenceFieldRole,
    ) -> Result<(usize, &ReferenceRoleContract), ReferenceTableError> {
        let key = ReferenceBindingKey {
            owner_kind,
            owner_type_id,
            field_name: field_name.to_owned(),
            role,
        };
        let contract_id = self.bindings.get(&key).copied().ok_or_else(|| {
            ReferenceTableError::InvalidSchema(format!(
                "missing reference binding for {owner_kind:?} type {owner_type_id:#018x} field {field_name:?}"
            ))
        })?;
        let contract = self.contracts.get(contract_id).ok_or_else(|| {
            ReferenceTableError::InvalidSchema(format!(
                "reference binding for {owner_kind:?} type {owner_type_id:#018x} field {field_name:?} names absent contract {contract_id}"
            ))
        })?;
        Ok((contract_id, contract))
    }

    pub(super) fn role_slot(
        &self,
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        field_name: &str,
        role: &ReferenceFieldRole,
    ) -> Result<(ReferenceEdgeSlot, ReferenceEdgeStorage), ReferenceTableError> {
        let layout =
            self.owner_layout(owner_kind, owner_type_id)
                .ok_or(ReferenceTableError::UnknownSerializedType {
                    owner_kind,
                    owner_type_id,
                })?;
        match role {
            ReferenceFieldRole::Fixed => {
                let field = layout
                    .fields
                    .iter()
                    .find(|field| field.name == field_name && field.type_tag == FIELD_TAG_REFERENCE_RID)
                    .ok_or_else(|| {
                        ReferenceTableError::InvalidSchema(format!(
                            "{owner_kind:?} type {owner_type_id:#018x} has no fixed RID field {field_name:?}"
                        ))
                    })?;
                Ok((
                    ReferenceEdgeSlot::Fixed {
                        field: field.name.clone(),
                        offset: field.ecs_offset,
                    },
                    ReferenceEdgeStorage::Direct,
                ))
            }
            ReferenceFieldRole::Dynamic { aggregate_path, .. } => {
                let field = layout
                    .dynamic_fields
                    .iter()
                    .find(|field| field.name == field_name)
                    .ok_or_else(|| {
                        ReferenceTableError::InvalidSchema(format!(
                            "{owner_kind:?} type {owner_type_id:#018x} has no dynamic RID field {field_name:?}"
                        ))
                    })?;
                let storage = match field.kind {
                    DynamicFieldKind::Scalar => ReferenceEdgeStorage::Direct,
                    DynamicFieldKind::Array => ReferenceEdgeStorage::Array,
                    DynamicFieldKind::List => ReferenceEdgeStorage::List,
                    DynamicFieldKind::Set => ReferenceEdgeStorage::Set,
                    DynamicFieldKind::Dictionary => ReferenceEdgeStorage::DictionaryValue,
                };
                Ok((
                    ReferenceEdgeSlot::Dynamic {
                        field: field.name.clone(),
                        index: None,
                        aggregate_path: aggregate_path.clone(),
                    },
                    storage,
                ))
            }
        }
    }

    pub(super) fn build_reference_entry(
        &self,
        concrete_type_id: u64,
        payload: ReferencePayload,
        gc_handle: GCHandle,
    ) -> Result<ReferenceEntry, ReferenceTableError> {
        self.ensure_valid()?;
        let layout = self
            .reference_layout(concrete_type_id)
            .ok_or(ReferenceTableError::UnknownConcreteType(concrete_type_id))?;
        if !layout.factory_eligible {
            return Err(ReferenceTableError::ReferenceTypeNotFactoryEligible {
                concrete_type_id: layout.canonical_type_id,
                full_name: layout.full_name.clone(),
            });
        }
        let links =
            self.validate_owner_payload(SerializedTypeOwnerKind::Reference, layout.canonical_type_id, &payload)?;
        let dynamic_revisions = payload.dynamic.keys().map(|name| (name.clone(), 1)).collect();
        let dynamic_reference_indexes = build_dynamic_reference_indexes(&links)?;
        Ok(ReferenceEntry {
            concrete_type_id: layout.canonical_type_id,
            layout_id: layout.layout_id,
            payload,
            links,
            gc_handle,
            owner_revision: 1,
            fixed_revision: 1,
            dynamic_revisions,
            dynamic_reference_indexes,
        })
    }

    pub(super) fn default_reference_payload(
        &self,
        concrete_type_id: u64,
    ) -> Result<ReferencePayload, ReferenceTableError> {
        self.ensure_valid()?;
        let layout = self
            .reference_layout(concrete_type_id)
            .ok_or(ReferenceTableError::UnknownConcreteType(concrete_type_id))?;
        let mut dynamic = BTreeMap::new();
        for field in &layout.field_blob.dynamic_fields {
            let default = layout
                .field_blob
                .dynamic_defaults
                .iter()
                .find(|default| default.name == field.name)
                .ok_or_else(|| {
                    ReferenceTableError::InvalidSchema(format!(
                        "reference type {:?} has no default payload for dynamic field {:?}",
                        layout.full_name, field.name
                    ))
                })?;
            dynamic.insert(field.name.clone(), default.bytes.clone());
        }
        Ok(ReferencePayload::new(layout.field_blob.default_blob.clone(), dynamic))
    }

    pub(super) fn remap_detached_payload(
        &self,
        concrete_type_id: u64,
        payload: &ReferencePayload,
        mut remap: impl FnMut(u64) -> Result<ReferenceId, ReferenceTableError>,
    ) -> Result<ReferencePayload, ReferenceTableError> {
        self.ensure_valid()?;
        let layout = self
            .reference_layout(concrete_type_id)
            .ok_or(ReferenceTableError::UnknownConcreteType(concrete_type_id))?;
        let mut remapped = payload.clone();
        let expected_fixed = usize::try_from(layout.field_blob.blob_size).map_err(|_| {
            ReferenceTableError::InvalidSchema(format!(
                "reference type {:?} fixed blob size is not addressable",
                layout.full_name
            ))
        })?;
        if remapped.fixed.len() != expected_fixed {
            return Err(ReferenceTableError::FixedPayloadSize {
                owner_kind: SerializedTypeOwnerKind::Reference,
                owner_type_id: layout.canonical_type_id,
                expected: expected_fixed,
                actual: remapped.fixed.len(),
            });
        }

        for field in &layout.field_blob.fields {
            if field.type_tag != FIELD_TAG_REFERENCE_RID {
                continue;
            }
            let start = usize::from(field.ecs_offset);
            remap_rid_at(&mut remapped.fixed, start, &mut remap)?;
        }

        for field in &layout.field_blob.dynamic_fields {
            let bytes =
                remapped
                    .dynamic
                    .get_mut(&field.name)
                    .ok_or_else(|| ReferenceTableError::MissingDynamicField {
                        owner_kind: SerializedTypeOwnerKind::Reference,
                        owner_type_id: layout.canonical_type_id,
                        field_name: field.name.clone(),
                    })?;
            let offsets = detached_dynamic_rid_offsets(
                SerializedTypeOwnerKind::Reference,
                layout.canonical_type_id,
                field,
                bytes,
            )?;
            for offset in offsets {
                remap_rid_at(bytes, offset, &mut remap)?;
            }
            canonicalize_remapped_set(field, bytes)?;
        }

        Ok(remapped)
    }
}
