use std::collections::BTreeMap;
use std::num::{NonZeroU32, NonZeroU64};

use acacia_script_fields::field_map::field_ids::DeterministicFieldIds;
use acacia_script_fields::field_map::{
    FieldBlobEntry, FieldMapResource, element_fixed_size, reflection::canonical_script_layout_fingerprint,
};

use super::super::entity::NetworkEntityId;
use super::super::ownership::NetworkEntityOwner;
use super::super::schema::ScriptSchemaRow;
use super::super::wire::{
    InputAck, NetworkScriptKey, ReplicatedNode, ReplicationWireError, SnapshotBatch, SnapshotTime,
};
use super::snapshot::read_script_key;
use super::{
    ScriptFieldSchema, ScriptRecordSchema, ScriptReplicationCatalog, ScriptReplicationError, ScriptReplicationType,
    ScriptSnapshot, decode_script_snapshot,
};

/// What both peers agree on for one script type.
#[derive(Clone, Debug, Eq, PartialEq)]
pub(super) struct WireRecord {
    /// The index of the type's row in the agreed schema.
    pub(super) position: u64,
    pub(super) type_id: u64,
    pub(super) layout_id: u64,
    pub(super) schema_id: u64,
    /// The local id of each replicated field, in the order of the row.
    pub(super) fields: Vec<NonZeroU32>,
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub(super) struct WireContracts {
    /// By local type.
    pub(super) records: BTreeMap<u64, WireRecord>,
    /// The local type of each network type, in the order of the schema rows.
    pub(super) local_types: BTreeMap<u64, u64>,
    /// The local type of each row.
    pub(super) rows: Vec<u64>,
}

/// A received batch in local identities. Its scripts are decoded beside it, in
/// the order of `script_keys`.
pub(crate) struct LocalSnapshotBatch<'a> {
    network: &'a SnapshotBatch,
    removed_scripts: Vec<NetworkScriptKey>,
    input_acks: Vec<InputAck>,
    script_keys: Vec<NetworkScriptKey>,
}

impl LocalSnapshotBatch<'_> {
    pub(crate) const fn sequence(&self) -> NonZeroU64 {
        self.network.sequence()
    }

    pub(crate) const fn time(&self) -> SnapshotTime {
        self.network.time()
    }

    pub(crate) fn spawns(&self) -> &[NetworkEntityId] {
        self.network.spawns()
    }

    pub(crate) fn despawns(&self) -> &[NetworkEntityId] {
        self.network.despawns()
    }

    pub(crate) fn owners(&self) -> &[NetworkEntityOwner] {
        self.network.owners()
    }

    pub(crate) fn nodes(&self) -> &[ReplicatedNode] {
        self.network.nodes()
    }

    pub(crate) fn removed_scripts(&self) -> &[NetworkScriptKey] {
        &self.removed_scripts
    }

    pub(crate) fn input_acks(&self) -> &[InputAck] {
        &self.input_acks
    }

    /// The scripts the batch holds state for, sorted.
    pub(crate) fn script_keys(&self) -> &[NetworkScriptKey] {
        &self.script_keys
    }
}

fn invalid(message: impl ToString) -> ScriptReplicationError {
    ScriptReplicationError::InvalidMetadata(message.to_string())
}

fn canonical_fields(entry: &FieldBlobEntry) -> Result<FieldBlobEntry, ScriptReplicationError> {
    let mut wire = entry.clone();
    wire.fields.retain(|field| field.replication.replicated);
    wire.dynamic_fields.retain(|field| field.replication.replicated);
    wire.fields
        .sort_by(|left, right| left.name.encode_utf16().cmp(right.name.encode_utf16()));
    let mut offset = 0usize;
    for field in &mut wire.fields {
        field.ecs_offset = offset.try_into().map_err(invalid)?;
        offset += element_fixed_size(field.type_tag).ok_or_else(|| invalid("unsupported network field"))?;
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
        let mut local_types = BTreeMap::new();
        for &local_type in records.keys() {
            let type_id = types[&local_type].network_type_id;
            if type_id == 0 || local_types.insert(type_id, local_type).is_some() {
                return Err(invalid("network contracts must have unique nonzero identities"));
            }
        }
        let rows = local_types.values().copied().collect::<Vec<_>>();
        let mut contracts = BTreeMap::new();
        for (position, (&type_id, &local_type)) in local_types.iter().enumerate() {
            let record = &records[&local_type];
            let entry = canonical_fields(field_map.get_by_id(local_type).expect("validated metadata"))?;
            let field_schema = field_map.network_schema_for_fields(&entry).map_err(invalid)?;
            let fields = DeterministicFieldIds::from_blob(&entry)
                .map_err(invalid)?
                .assignments()
                .iter()
                .map(|assignment| {
                    record
                        .fields
                        .iter()
                        .find(|field| field.canonical_name == assignment.canonical_name)
                        .map(|field| field.field_id)
                        .ok_or_else(|| invalid("network field has no local storage"))
                })
                .collect::<Result<Vec<_>, _>>()?;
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
            contracts.insert(
                local_type,
                WireRecord {
                    position: position as u64,
                    type_id,
                    layout_id: entry.layout_fingerprint,
                    schema_id,
                    fields,
                },
            );
        }
        Ok(Self {
            records: contracts,
            local_types,
            rows,
        })
    }

    /// The local type of the row at `position`, which a peer sent.
    pub(super) fn local_type_at(&self, position: u64) -> Result<u64, ScriptReplicationError> {
        usize::try_from(position)
            .ok()
            .and_then(|index| self.rows.get(index))
            .copied()
            .ok_or(ScriptReplicationError::UnknownScriptPosition { position })
    }

    pub(super) fn schema_rows(&self) -> Vec<ScriptSchemaRow> {
        self.rows
            .iter()
            .map(|local| {
                let record = &self.records[local];
                ScriptSchemaRow::new(record.type_id, record.layout_id, record.schema_id)
            })
            .collect()
    }
}

impl ScriptReplicationCatalog {
    /// The replicated fields of a type of the catalog, in the order of its row.
    pub(crate) fn row_fields(&self, local_type: u64) -> impl Iterator<Item = &ScriptFieldSchema> {
        let schema = &self.records[&local_type];
        self.wire.records[&local_type].fields.iter().map(|field_id| {
            schema
                .field(*field_id)
                .expect("a contract names the fields of its schema")
        })
    }

    pub fn network_type_id(&self, local_type: u64) -> Option<u64> {
        self.wire.records.get(&local_type).map(|record| record.type_id)
    }

    pub fn local_script_type_id(&self, network_type: u64) -> Option<u64> {
        self.wire.local_types.get(&network_type).copied()
    }

    /// Puts a batch of local identities into the order and the identities of
    /// the agreed schema. The scripts already name their types by it.
    pub fn encode_network_batch(&self, batch: &SnapshotBatch) -> Result<SnapshotBatch, ScriptReplicationError> {
        self.take_network_batch(&mut batch.clone())
    }

    /// [`Self::encode_network_batch`] with the scripts moved out of `batch`,
    /// which keeps the rest.
    pub(crate) fn take_network_batch(
        &self,
        batch: &mut SnapshotBatch,
    ) -> Result<SnapshotBatch, ScriptReplicationError> {
        let mut keys = Vec::with_capacity(batch.scripts().len());
        let mut scripts = Vec::with_capacity(batch.scripts().len());
        for (index, bytes) in batch.take_scripts().into_iter().enumerate() {
            let network_key = read_script_key(&bytes)?;
            let (entity, position) = network_key;
            let key = NetworkScriptKey::new(entity, self.wire.local_type_at(position)?).map_err(invalid)?;
            if keys.last().is_some_and(|previous| *previous >= key) {
                return Err(ScriptReplicationError::NonCanonicalSnapshotOrder { index });
            }
            keys.push(key);
            scripts.push((network_key, bytes));
        }
        check_input_acks(batch.input_acks(), &keys)?;
        scripts.sort_unstable_by_key(|(key, _)| *key);
        let (removals, input_acks) = map_keys(batch, |local_type| self.network_type_id(local_type))?;
        SnapshotBatch::new(
            batch.sequence(),
            batch.time(),
            batch.spawns().to_vec(),
            batch.despawns().to_vec(),
            removals,
            scripts.into_iter().map(|(_, bytes)| bytes).collect(),
        )
        .and_then(|mapped| mapped.with_owners(batch.owners().to_vec()))
        .and_then(|mapped| mapped.with_nodes(batch.nodes().to_vec()))
        .and_then(|mapped| mapped.with_input_acks(input_acks))
        .map_err(invalid)
    }

    /// Reads a received batch once: its identities in local terms, and its
    /// scripts, each of a known type and with the fields its sender marked.
    pub(crate) fn decode_network_batch<'a>(
        &self,
        batch: &'a SnapshotBatch,
    ) -> Result<(LocalSnapshotBatch<'a>, Vec<ScriptSnapshot>), ScriptReplicationError> {
        let mut scripts = Vec::with_capacity(batch.scripts().len());
        let mut previous = None;
        for (index, bytes) in batch.scripts().iter().enumerate() {
            let network_key = read_script_key(bytes)?;
            if previous.is_some_and(|previous| previous >= network_key) {
                return Err(ScriptReplicationError::NonCanonicalSnapshotOrder { index });
            }
            previous = Some(network_key);
            scripts.push(decode_script_snapshot(self, bytes)?);
        }
        scripts.sort_unstable_by_key(|script| (script.entity(), script.script_type_id()));
        let script_keys = scripts
            .iter()
            .map(|script| NetworkScriptKey::new(script.entity(), script.script_type_id()).map_err(invalid))
            .collect::<Result<Vec<_>, _>>()?;
        let (removed_scripts, input_acks) = map_keys(batch, |network_type| self.local_script_type_id(network_type))?;
        check_input_acks(&input_acks, &script_keys)?;
        let local = LocalSnapshotBatch {
            network: batch,
            removed_scripts,
            input_acks,
            script_keys,
        };
        Ok((local, scripts))
    }
}

/// Refuses an acknowledgment of a script that is not among the sorted `keys`.
fn check_input_acks(acks: &[InputAck], keys: &[NetworkScriptKey]) -> Result<(), ScriptReplicationError> {
    if acks.iter().any(|ack| keys.binary_search(&ack.key()).is_err()) {
        return Err(invalid(ReplicationWireError::InvalidInputAck));
    }
    Ok(())
}

/// The removals and the acknowledgments of `batch`, their types mapped and
/// sorted again.
fn map_keys(
    batch: &SnapshotBatch,
    map_type: impl Fn(u64) -> Option<u64>,
) -> Result<(Vec<NetworkScriptKey>, Vec<InputAck>), ScriptReplicationError> {
    let map_key = |key: NetworkScriptKey| {
        let type_id = map_type(key.script_type_id()).ok_or(ScriptReplicationError::UnknownScriptSchema {
            script_type_id: key.script_type_id(),
        })?;
        NetworkScriptKey::new(key.entity(), type_id).map_err(invalid)
    };
    let mut removals = batch
        .removed_scripts()
        .iter()
        .map(|key| map_key(*key))
        .collect::<Result<Vec<_>, _>>()?;
    removals.sort_unstable();
    let mut input_acks = batch
        .input_acks()
        .iter()
        .map(|ack| InputAck::new(map_key(ack.key())?, ack.owner(), ack.sequence()).map_err(invalid))
        .collect::<Result<Vec<_>, _>>()?;
    input_acks.sort_unstable_by_key(|ack| ack.key());
    Ok((removals, input_acks))
}
