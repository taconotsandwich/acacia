use std::collections::BTreeMap;
use std::num::NonZeroU32;

use acacia_scripting_core::field_map::{
    canonical_script_layout_fingerprint, element_fixed_size, FieldBlobEntry, FieldMapResource,
};
use acacia_scripting_core::script_packet::DeterministicFieldIds;

use super::super::ecs_ir_wire::{EcsIrScriptKey, EcsIrSnapshotBatch};
use super::super::schema::ScriptSchemaRow;
use super::{
    decode_script_snapshot, encode_script_snapshot, ScriptRecordSchema, ScriptReplicationCatalog,
    ScriptReplicationError, ScriptReplicationType, ScriptSnapshot,
};

#[derive(Clone, Debug, Eq, PartialEq)]
struct WireRecord {
    type_id: u64,
    layout_id: u64,
    schema_id: u64,
    fields: BTreeMap<NonZeroU32, NonZeroU32>,
    local_fields: BTreeMap<NonZeroU32, NonZeroU32>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct WireContracts {
    records: BTreeMap<u64, WireRecord>,
    local_types: BTreeMap<u64, u64>,
}

fn invalid(message: impl ToString) -> ScriptReplicationError {
    ScriptReplicationError::InvalidMetadata(message.to_string())
}

fn canonical_fields(entry: &FieldBlobEntry) -> Result<FieldBlobEntry, ScriptReplicationError> {
    let mut wire = entry.clone();
    wire.fields.retain(|field| field.replication.replicated);
    wire.dynamic_fields
        .retain(|field| field.replication.replicated);
    wire.fields
        .sort_by(|left, right| left.name.encode_utf16().cmp(right.name.encode_utf16()));
    let mut offset = 0usize;
    for field in &mut wire.fields {
        field.ecs_offset = offset.try_into().map_err(invalid)?;
        offset += element_fixed_size(field.type_tag)
            .ok_or_else(|| invalid("unsupported network field"))?;
    }
    wire.blob_size = offset.try_into().map_err(invalid)?;
    wire.blob_alignment = 1;
    wire.default_blob = vec![0; offset];
    wire.dynamic_defaults.clear();
    wire.layout_fingerprint = canonical_script_layout_fingerprint(&wire).map_err(invalid)?;
    Ok(wire)
}

impl WireContracts {
    pub(super) fn compile(
        field_map: &FieldMapResource,
        types: &BTreeMap<u64, ScriptReplicationType<'_>>,
        records: &BTreeMap<u64, ScriptRecordSchema>,
        requirements: &BTreeMap<u64, Vec<u64>>,
    ) -> Result<Self, ScriptReplicationError> {
        let mut result = Self::default();
        for (&local_type, record) in records {
            let type_id = types[&local_type].network_type_id;
            if type_id == 0 || result.local_types.insert(type_id, local_type).is_some() {
                return Err(invalid(
                    "network contracts must have unique nonzero identities",
                ));
            }
            let entry =
                canonical_fields(field_map.get_by_id(local_type).expect("validated metadata"))?;
            let field_schema = field_map
                .network_schema_for_fields(&entry)
                .map_err(invalid)?;
            let assignments = DeterministicFieldIds::from_blob(&entry).map_err(invalid)?;
            let mut fields = BTreeMap::new();
            let mut local_fields = BTreeMap::new();
            for assignment in assignments.assignments() {
                let field = record
                    .fields
                    .iter()
                    .find(|field| field.canonical_name == assignment.canonical_name)
                    .ok_or_else(|| invalid("network field has no local storage"))?;
                let wire_id =
                    NonZeroU32::new(assignment.id).ok_or_else(|| invalid("zero network field"))?;
                fields.insert(field.field_id, wire_id);
                local_fields.insert(wire_id, field.field_id);
            }
            let mut dependencies = requirements[&local_type]
                .iter()
                .map(|id| types[id].network_type_id)
                .collect::<Vec<_>>();
            dependencies.sort_unstable();
            let mut hash = xxhash_rust::xxh3::Xxh3::new();
            hash.update(b"acacia.script-wire-contract\0");
            hash.update(&type_id.to_le_bytes());
            hash.update(&field_schema.to_le_bytes());
            hash.update(&(dependencies.len() as u64).to_le_bytes());
            for dependency in dependencies {
                hash.update(&dependency.to_le_bytes());
            }
            let schema_id = hash.digest();
            if schema_id == 0 {
                return Err(invalid("reserved zero network schema"));
            }
            result.records.insert(
                local_type,
                WireRecord {
                    type_id,
                    layout_id: entry.layout_fingerprint,
                    schema_id,
                    fields,
                    local_fields,
                },
            );
        }
        Ok(result)
    }

    pub(super) fn rows(&self) -> Vec<ScriptSchemaRow> {
        self.local_types
            .values()
            .map(|local| {
                let record = &self.records[local];
                ScriptSchemaRow::new(record.type_id, record.layout_id, record.schema_id)
            })
            .collect()
    }
}

impl ScriptReplicationCatalog {
    pub fn network_type_id(&self, local_type: u64) -> Option<u64> {
        self.wire
            .records
            .get(&local_type)
            .map(|record| record.type_id)
    }

    pub fn local_script_type_id(&self, network_type: u64) -> Option<u64> {
        self.wire.local_types.get(&network_type).copied()
    }

    pub fn encode_network_batch(
        &self,
        batch: &EcsIrSnapshotBatch,
    ) -> Result<EcsIrSnapshotBatch, ScriptReplicationError> {
        self.map_batch(batch, true)
    }

    pub fn decode_network_batch(
        &self,
        batch: &EcsIrSnapshotBatch,
    ) -> Result<EcsIrSnapshotBatch, ScriptReplicationError> {
        self.map_batch(batch, false)
    }

    fn map_batch(
        &self,
        batch: &EcsIrSnapshotBatch,
        outbound: bool,
    ) -> Result<EcsIrSnapshotBatch, ScriptReplicationError> {
        let mut scripts = Vec::with_capacity(batch.scripts().len());
        let mut previous = None;
        for (index, bytes) in batch.scripts().iter().enumerate() {
            let snapshot = decode_script_snapshot(bytes)?;
            let key = (snapshot.entity(), snapshot.script_type_id());
            if previous.is_some_and(|previous| previous >= key) {
                return Err(ScriptReplicationError::NonCanonicalSnapshotOrder { index });
            }
            previous = Some(key);
            let mapped = self.map_snapshot(snapshot, outbound)?;
            scripts.push((
                (mapped.entity(), mapped.script_type_id()),
                encode_script_snapshot(&mapped)?,
            ));
        }
        scripts.sort_unstable_by_key(|(key, _)| *key);
        let mut removals = batch
            .removed_scripts()
            .iter()
            .map(|key| {
                let type_id = if outbound {
                    self.network_type_id(key.script_type_id())
                } else {
                    self.local_script_type_id(key.script_type_id())
                }
                .ok_or(ScriptReplicationError::UnknownScriptSchema {
                    script_type_id: key.script_type_id(),
                })?;
                EcsIrScriptKey::new(key.entity(), type_id).map_err(invalid)
            })
            .collect::<Result<Vec<_>, _>>()?;
        removals.sort_unstable();
        let mut input_acks = batch
            .input_acks()
            .iter()
            .map(|ack| {
                let key = ack.key();
                let type_id = if outbound {
                    self.network_type_id(key.script_type_id())
                } else {
                    self.local_script_type_id(key.script_type_id())
                }
                .ok_or(ScriptReplicationError::UnknownScriptSchema {
                    script_type_id: key.script_type_id(),
                })?;
                super::super::ecs_ir_wire::EcsIrInputAck::new(
                    EcsIrScriptKey::new(key.entity(), type_id).map_err(invalid)?,
                    ack.owner(),
                    ack.sequence(),
                    ack.server_tick(),
                )
                .map_err(invalid)
            })
            .collect::<Result<Vec<_>, _>>()?;
        input_acks.sort_unstable_by_key(|ack| ack.key());
        EcsIrSnapshotBatch::new(
            batch.sequence(),
            batch.spawns().to_vec(),
            batch.despawns().to_vec(),
            removals,
            scripts.into_iter().map(|(_, bytes)| bytes).collect(),
        )
        .and_then(|batch_mapped| batch_mapped.with_owners(batch.owners().to_vec()))
        .and_then(|batch_mapped| batch_mapped.with_nodes(batch.nodes().to_vec()))
        .and_then(|batch_mapped| batch_mapped.with_input_acks(input_acks))
        .map_err(invalid)
    }

    fn map_snapshot(
        &self,
        mut snapshot: ScriptSnapshot,
        outbound: bool,
    ) -> Result<ScriptSnapshot, ScriptReplicationError> {
        let local_type = if outbound {
            Some(snapshot.script_type_id())
        } else {
            self.local_script_type_id(snapshot.script_type_id())
        }
        .ok_or(ScriptReplicationError::UnknownScriptSchema {
            script_type_id: snapshot.script_type_id(),
        })?;
        let local = self
            .record(local_type)
            .ok_or(ScriptReplicationError::UnknownScriptSchema {
                script_type_id: local_type,
            })?;
        let wire = &self.wire.records[&local_type];
        let (expected_layout, expected_schema, type_id, layout_id, schema_id, fields) = if outbound
        {
            (
                local.layout_id.get(),
                local.network_schema_id.get(),
                wire.type_id,
                wire.layout_id,
                wire.schema_id,
                &wire.fields,
            )
        } else {
            (
                wire.layout_id,
                wire.schema_id,
                local_type,
                local.layout_id.get(),
                local.network_schema_id.get(),
                &wire.local_fields,
            )
        };
        if snapshot.layout_id() != expected_layout
            || snapshot.network_schema_id() != expected_schema
        {
            return Err(ScriptReplicationError::SchemaIdentityMismatch {
                script_type_id: snapshot.script_type_id(),
                expected_layout,
                actual_layout: snapshot.layout_id(),
                expected_network_schema: expected_schema,
                actual_network_schema: snapshot.network_schema_id(),
            });
        }
        for field in &mut snapshot.fields {
            field.field_id =
                *fields
                    .get(&field.field_id)
                    .ok_or(ScriptReplicationError::UnexpectedField {
                        field_id: field.field_id,
                    })?;
        }
        snapshot.fields.sort_unstable_by_key(|field| field.field_id);
        ScriptSnapshot::try_new(
            snapshot.entity,
            type_id,
            layout_id,
            schema_id,
            snapshot.fields,
            snapshot.reference_attachment,
        )
    }
}
