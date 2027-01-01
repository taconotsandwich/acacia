use std::num::NonZeroU32;

use acacia_script_fields::field_map::validate_dynamic_field_payload;
use acacia_script_fields::{DynamicFieldEncoding, DynamicFieldValue, DynamicScriptFields};

use super::super::entity::NetworkEntityId;
use super::catalog::{ScriptFieldSchema, ScriptFieldStorage, ScriptRecordSchema, ScriptReplicationCatalog};
use super::error::ScriptReplicationError;
use super::snapshot::{
    EncodedScript, ScriptFieldRecord, ScriptReferenceAttachment, ScriptSnapshot, validate_field, validate_field_order,
};

pub struct DetachedScriptReferences {
    fields: Vec<ScriptFieldRecord>,
    attachment: ScriptReferenceAttachment,
}

impl DetachedScriptReferences {
    pub fn try_new(
        fields: Vec<ScriptFieldRecord>,
        attachment: ScriptReferenceAttachment,
    ) -> Result<Self, ScriptReplicationError> {
        if fields.is_empty() {
            return Err(ScriptReplicationError::ReferenceAttachmentWithoutFields);
        }
        validate_field_order(&fields)?;
        Ok(Self { fields, attachment })
    }
}

pub fn extract_script_snapshot(
    catalog: &ScriptReplicationCatalog,
    entity: NetworkEntityId,
    script_type_id: u64,
    fixed_blob: Option<&[u8]>,
    dynamic_fields: Option<&DynamicScriptFields>,
    detached_references: Option<DetachedScriptReferences>,
) -> Result<ScriptSnapshot, ScriptReplicationError> {
    let schema = known_schema(catalog, script_type_id)?;
    let bytes = collect_fields(schema, fixed_blob, dynamic_fields, detached_references.as_ref())?;
    let fields = schema
        .fields
        .iter()
        .zip(bytes)
        .map(|(field, bytes)| ScriptFieldRecord {
            field_id: field.field_id,
            storage: field.storage,
            policy: field.policy,
            bytes: bytes.to_vec(),
        })
        .collect();
    ScriptSnapshot::try_new(
        entity,
        schema.script_type_id.get(),
        schema.layout_id.get(),
        schema.network_schema_id.get(),
        fields,
        detached_references.map(|references| references.attachment),
    )
}

/// What [`extract_script_snapshot`] and then [`EncodedScript::encode`] make of
/// a script, without the snapshot between them.
pub(crate) fn encode_stored_script(
    catalog: &ScriptReplicationCatalog,
    entity: NetworkEntityId,
    script_type_id: u64,
    fixed_blob: Option<&[u8]>,
    dynamic_fields: Option<&DynamicScriptFields>,
    detached_references: Option<&DetachedScriptReferences>,
) -> Result<EncodedScript, ScriptReplicationError> {
    let schema = known_schema(catalog, script_type_id)?;
    let fields = collect_fields(schema, fixed_blob, dynamic_fields, detached_references)?;
    let attachment = detached_references.map(|references| &references.attachment);
    EncodedScript::encode_fields(catalog, schema, entity, &fields, attachment)
}

fn known_schema(
    catalog: &ScriptReplicationCatalog,
    script_type_id: u64,
) -> Result<&ScriptRecordSchema, ScriptReplicationError> {
    catalog
        .record(script_type_id)
        .ok_or(ScriptReplicationError::UnknownScriptSchema { script_type_id })
}

/// The checked bytes of every field of `schema`, in its order. The reference
/// fields come from `detached_references`, which holds all of them and no other.
pub(super) fn collect_fields<'a>(
    schema: &ScriptRecordSchema,
    fixed_blob: Option<&'a [u8]>,
    dynamic_fields: Option<&'a DynamicScriptFields>,
    detached_references: Option<&'a DetachedScriptReferences>,
) -> Result<Vec<&'a [u8]>, ScriptReplicationError> {
    let script_type_id = schema.script_type_id.get();
    let reference_fields = detached_references.map_or(&[][..], |references| &references.fields);
    let mut reference_index = 0usize;
    let mut fields = Vec::with_capacity(schema.fields.len());
    for field in &schema.fields {
        if field.contains_reference_ordinals {
            let reference =
                reference_fields
                    .get(reference_index)
                    .ok_or(ScriptReplicationError::MissingDetachedReferenceField {
                        field_id: field.field_id,
                    })?;
            if reference.field_id != field.field_id {
                return Err(ScriptReplicationError::MissingDetachedReferenceField {
                    field_id: field.field_id,
                });
            }
            validate_field_record(field, reference)?;
            fields.push(reference.bytes());
            reference_index += 1;
            continue;
        }
        let bytes = match field.storage {
            ScriptFieldStorage::Fixed => {
                let blob = fixed_blob.ok_or(ScriptReplicationError::MissingFixedBlob)?;
                if blob.len() != schema.fixed_blob_size {
                    return Err(ScriptReplicationError::FixedBlobSizeMismatch {
                        expected: schema.fixed_blob_size,
                        actual: blob.len(),
                    });
                }
                let offset = field.fixed_offset.expect("fixed field offset");
                let size = field.fixed_size.expect("fixed field size");
                &blob[offset..offset + size]
            }
            ScriptFieldStorage::Dynamic => {
                let storage = dynamic_fields.ok_or(ScriptReplicationError::MissingDynamicStorage)?;
                let dynamic = field.dynamic_entry.as_ref().expect("dynamic metadata");
                let value = storage.get(script_type_id, &dynamic.name).ok_or_else(|| {
                    ScriptReplicationError::MissingDynamicField {
                        field_id: field.field_id,
                        name: dynamic.name.clone(),
                    }
                })?;
                if value.encoding != DynamicFieldEncoding::Binary
                    || !validate_dynamic_field_payload(&value.bytes, dynamic)
                {
                    return Err(ScriptReplicationError::MalformedDynamicField {
                        field_id: field.field_id,
                    });
                }
                value.bytes.as_slice()
            }
        };
        validate_field(field.field_id.get(), field.storage, field.policy, bytes)?;
        fields.push(bytes);
    }
    if let Some(unexpected) = reference_fields.get(reference_index) {
        return Err(ScriptReplicationError::UnexpectedDetachedReferenceField {
            field_id: unexpected.field_id,
        });
    }
    Ok(fields)
}

#[derive(Debug, Eq, PartialEq)]
pub struct PreparedScriptReferenceApply {
    fields: Vec<ScriptFieldRecord>,
    attachment: ScriptReferenceAttachment,
}

impl PreparedScriptReferenceApply {
    pub fn fields(&self) -> &[ScriptFieldRecord] {
        &self.fields
    }

    pub const fn attachment(&self) -> &ScriptReferenceAttachment {
        &self.attachment
    }

    pub fn into_parts(self) -> (Vec<ScriptFieldRecord>, ScriptReferenceAttachment) {
        (self.fields, self.attachment)
    }
}

#[derive(Debug, Eq, PartialEq)]
struct FixedFieldPatch {
    offset: usize,
    bytes: Vec<u8>,
}

#[derive(Debug, Eq, PartialEq)]
pub struct PreparedScriptStorageApply {
    script_type_id: u64,
    fixed_blob_size: usize,
    fixed: Vec<FixedFieldPatch>,
    dynamic: Vec<(String, DynamicFieldValue)>,
}

impl PreparedScriptStorageApply {
    pub fn commit(
        self,
        fixed_blob: Option<&mut [u8]>,
        dynamic_fields: Option<&mut DynamicScriptFields>,
    ) -> Result<(), ScriptReplicationError> {
        if !self.fixed.is_empty() {
            let actual = fixed_blob.as_ref().map_or(0, |blob| blob.len());
            if actual != self.fixed_blob_size {
                return Err(ScriptReplicationError::FixedBlobSizeMismatch {
                    expected: self.fixed_blob_size,
                    actual,
                });
            }
        }
        if !self.dynamic.is_empty() && dynamic_fields.is_none() {
            return Err(ScriptReplicationError::MissingDynamicStorage);
        }

        if let Some(blob) = fixed_blob {
            for patch in self.fixed {
                blob[patch.offset..patch.offset + patch.bytes.len()].copy_from_slice(&patch.bytes);
            }
        }
        if let Some(storage) = dynamic_fields {
            storage.set_batch(self.script_type_id, self.dynamic);
        }
        Ok(())
    }
}

#[derive(Debug, Eq, PartialEq)]
pub struct PreparedScriptApply {
    entity: NetworkEntityId,
    script_type_id: u64,
    layout_id: u64,
    network_schema_id: u64,
    registration_revision: u64,
    missing_field: Option<NonZeroU32>,
    storage: PreparedScriptStorageApply,
    references: Option<PreparedScriptReferenceApply>,
}

impl PreparedScriptApply {
    pub const fn entity(&self) -> NetworkEntityId {
        self.entity
    }

    pub const fn script_type_id(&self) -> u64 {
        self.script_type_id
    }

    pub const fn references(&self) -> Option<&PreparedScriptReferenceApply> {
        self.references.as_ref()
    }

    /// The first replicated field the snapshot lacks. A script that is not there
    /// yet has no value to keep for it.
    pub(crate) const fn missing_field(&self) -> Option<NonZeroU32> {
        self.missing_field
    }

    pub fn resolve_references(
        self,
        catalog: &ScriptReplicationCatalog,
        resolved_fields: Vec<ScriptFieldRecord>,
    ) -> Result<PreparedScriptStorageApply, ScriptReplicationError> {
        if catalog.registration_revision != self.registration_revision {
            return Err(ScriptReplicationError::RegistrationRevisionMismatch {
                expected: self.registration_revision,
                actual: catalog.registration_revision,
            });
        }
        let schema = catalog
            .record(self.script_type_id)
            .ok_or(ScriptReplicationError::UnknownScriptSchema {
                script_type_id: self.script_type_id,
            })?;
        if schema.layout_id.get() != self.layout_id || schema.network_schema_id.get() != self.network_schema_id {
            return Err(ScriptReplicationError::SchemaIdentityMismatch {
                script_type_id: self.script_type_id,
                expected_layout: self.layout_id,
                actual_layout: schema.layout_id.get(),
                expected_network_schema: self.network_schema_id,
                actual_network_schema: schema.network_schema_id.get(),
            });
        }
        let references = self
            .references
            .ok_or(ScriptReplicationError::NoReferenceIntegrationPending)?;
        validate_field_order(&resolved_fields)?;
        if references.fields.len() != resolved_fields.len() {
            return Err(ScriptReplicationError::ResolvedReferenceFieldCountMismatch {
                expected: references.fields.len(),
                actual: resolved_fields.len(),
            });
        }

        let mut storage = self.storage;
        for (ordinal_field, resolved_field) in references.fields.iter().zip(resolved_fields) {
            if ordinal_field.field_id != resolved_field.field_id
                || ordinal_field.storage != resolved_field.storage
                || ordinal_field.policy != resolved_field.policy
            {
                return Err(ScriptReplicationError::ResolvedReferenceFieldMismatch {
                    expected_id: ordinal_field.field_id,
                    actual_id: resolved_field.field_id,
                });
            }
            let field_schema =
                schema
                    .field(resolved_field.field_id)
                    .ok_or(ScriptReplicationError::UnexpectedField {
                        field_id: resolved_field.field_id,
                    })?;
            if !field_schema.contains_reference_ordinals {
                return Err(ScriptReplicationError::ResolvedNonReferenceField {
                    field_id: resolved_field.field_id,
                });
            }
            validate_field_record(field_schema, &resolved_field)?;
            match field_schema.storage {
                ScriptFieldStorage::Fixed => storage.fixed.push(FixedFieldPatch {
                    offset: field_schema.fixed_offset.expect("fixed field offset"),
                    bytes: resolved_field.bytes,
                }),
                ScriptFieldStorage::Dynamic => storage.dynamic.push((
                    field_schema.canonical_name.clone(),
                    DynamicFieldValue::binary(resolved_field.bytes),
                )),
            }
        }
        storage.fixed.sort_unstable_by_key(|patch| patch.offset);
        storage.dynamic.sort_unstable_by(|left, right| left.0.cmp(&right.0));
        Ok(storage)
    }

    pub fn into_parts(self) -> (PreparedScriptStorageApply, Option<PreparedScriptReferenceApply>) {
        (self.storage, self.references)
    }

    pub fn commit(
        self,
        fixed_blob: Option<&mut [u8]>,
        dynamic_fields: Option<&mut DynamicScriptFields>,
    ) -> Result<(), ScriptReplicationError> {
        if self.references.is_some() {
            return Err(ScriptReplicationError::ReferenceIntegrationRequired);
        }
        self.storage.commit(fixed_blob, dynamic_fields)
    }
}

/// Checks the fields `snapshot` holds. The apply writes those and leaves the
/// others of the script as they are.
pub fn prepare_script_snapshot(
    catalog: &ScriptReplicationCatalog,
    snapshot: ScriptSnapshot,
) -> Result<PreparedScriptApply, ScriptReplicationError> {
    let schema = matching_schema(catalog, &snapshot)?;
    let mut missing_field = None;
    for expected in &schema.fields {
        match snapshot.field(expected.field_id) {
            Some(field) => validate_field_payload(expected, field)?,
            None => missing_field = missing_field.or(Some(expected.field_id)),
        }
    }

    let mut fixed = Vec::new();
    let mut dynamic = Vec::new();
    let mut reference_fields = Vec::new();
    for field in snapshot.fields {
        let expected = schema
            .field(field.field_id)
            .expect("snapshot fields were validated against the schema");
        if expected.contains_reference_ordinals {
            reference_fields.push(field);
            continue;
        }
        match expected.storage {
            ScriptFieldStorage::Fixed => fixed.push(FixedFieldPatch {
                offset: expected.fixed_offset.expect("fixed field offset"),
                bytes: field.bytes,
            }),
            ScriptFieldStorage::Dynamic => {
                let name = expected
                    .dynamic_entry
                    .as_ref()
                    .expect("dynamic field metadata")
                    .name
                    .clone();
                dynamic.push((name, DynamicFieldValue::binary(field.bytes)));
            }
        }
    }
    let references = snapshot
        .reference_attachment
        .map(|attachment| PreparedScriptReferenceApply {
            fields: reference_fields,
            attachment,
        });
    Ok(PreparedScriptApply {
        entity: snapshot.entity,
        script_type_id: snapshot.script_type_id.get(),
        layout_id: snapshot.layout_id.get(),
        network_schema_id: snapshot.network_schema_id.get(),
        registration_revision: catalog.registration_revision,
        missing_field,
        storage: PreparedScriptStorageApply {
            script_type_id: snapshot.script_type_id.get(),
            fixed_blob_size: schema.fixed_blob_size,
            fixed,
            dynamic,
        },
        references,
    })
}

/// The local schema of `snapshot`, once its identity, the shape of the fields
/// it holds and its reference attachment agree with it. The attachment belongs
/// to all reference fields together, so a snapshot holds every one or none.
pub(super) fn matching_schema<'a>(
    catalog: &'a ScriptReplicationCatalog,
    snapshot: &ScriptSnapshot,
) -> Result<&'a ScriptRecordSchema, ScriptReplicationError> {
    let schema = catalog
        .record(snapshot.script_type_id())
        .ok_or(ScriptReplicationError::UnknownScriptSchema {
            script_type_id: snapshot.script_type_id(),
        })?;
    if snapshot.layout_id != schema.layout_id || snapshot.network_schema_id != schema.network_schema_id {
        return Err(ScriptReplicationError::SchemaIdentityMismatch {
            script_type_id: snapshot.script_type_id(),
            expected_layout: schema.layout_id.get(),
            actual_layout: snapshot.layout_id(),
            expected_network_schema: schema.network_schema_id.get(),
            actual_network_schema: snapshot.network_schema_id(),
        });
    }
    let mut holds_references = false;
    for field in &snapshot.fields {
        let expected = schema
            .field(field.field_id)
            .ok_or(ScriptReplicationError::UnexpectedField {
                field_id: field.field_id,
            })?;
        validate_field_shape(expected, field)?;
        holds_references |= expected.contains_reference_ordinals;
    }
    match (holds_references, snapshot.reference_attachment.is_some()) {
        (true, false) => return Err(ScriptReplicationError::MissingReferenceAttachment),
        (false, true) => return Err(ScriptReplicationError::ReferenceAttachmentWithoutFields),
        (false, false) => return Ok(schema),
        (true, true) => {}
    }
    match schema
        .fields
        .iter()
        .find(|field| field.contains_reference_ordinals && snapshot.field(field.field_id).is_none())
    {
        Some(missing) => Err(ScriptReplicationError::MissingField {
            field_id: missing.field_id,
        }),
        None => Ok(schema),
    }
}

fn validate_field_record(
    expected: &ScriptFieldSchema,
    actual: &ScriptFieldRecord,
) -> Result<(), ScriptReplicationError> {
    validate_field_shape(expected, actual)?;
    validate_field_payload(expected, actual)
}

fn validate_field_shape(
    expected: &ScriptFieldSchema,
    actual: &ScriptFieldRecord,
) -> Result<(), ScriptReplicationError> {
    if expected.storage != actual.storage {
        return Err(ScriptReplicationError::FieldStorageMismatch {
            field_id: actual.field_id,
            expected: expected.storage,
            actual: actual.storage,
        });
    }
    if expected.policy != actual.policy {
        return Err(ScriptReplicationError::FieldPolicyMismatch {
            field_id: actual.field_id,
            expected: expected.policy,
            actual: actual.policy,
        });
    }
    match expected.fixed_size {
        Some(size) if actual.bytes.len() != size => Err(ScriptReplicationError::FixedFieldSizeMismatch {
            field_id: actual.field_id,
            expected: size,
            actual: actual.bytes.len(),
        }),
        _ => Ok(()),
    }
}

fn validate_field_payload(
    expected: &ScriptFieldSchema,
    actual: &ScriptFieldRecord,
) -> Result<(), ScriptReplicationError> {
    match &expected.dynamic_entry {
        Some(metadata) if !validate_dynamic_field_payload(&actual.bytes, metadata) => {
            Err(ScriptReplicationError::MalformedDynamicField {
                field_id: actual.field_id,
            })
        }
        _ => Ok(()),
    }
}
