use std::collections::{BTreeMap, BTreeSet};
use std::num::{NonZeroU32, NonZeroU64};

use acacia_scripting_core::field_map::SerializedTypeOwnerKind;
use acacia_scripting_core::reference_table::{
    DetachedReferenceGraph, DetachedReferenceGraphError, DetachedReferenceGraphLimits,
    DetachedReferenceId, MAX_REFERENCE_ID, ReferenceFieldRemapError, ReferenceFieldStorage,
    ReferenceId, ReferenceMark, ReferenceSchema, ReferenceTableError, ReferenceTableTransaction,
    ScriptReferenceTable,
};
use thiserror::Error;

use super::script::{
    DetachedScriptReferences, MAX_SCRIPT_REFERENCE_ATTACHMENT_BYTES, ScriptFieldRecord,
    ScriptFieldSchema, ScriptFieldStorage, ScriptRecordSchema, ScriptReferenceAttachment,
    ScriptReplicationError,
};

mod attachment;
mod fields;

use self::attachment::{
    decode_network_reference_attachment, encode_network_reference_attachment,
    prepare_network_reference_graph,
};
use self::fields::{
    collect_reference_roots, live_to_detached_mapping, reference_field_storage,
    remap_fields_to_detached, validate_reference_fields, validate_root_occurrences,
};

pub const MAX_SCRIPT_REFERENCE_ROOT_OCCURRENCES: u32 = 262_144;
pub const MAX_SCRIPT_REFERENCE_GRAPH_NODES: u32 = 65_535;
pub const MAX_SCRIPT_REFERENCE_GRAPH_PAYLOAD_BYTES: usize = 8 * 1024 * 1024;
pub const MAX_NETWORK_REFERENCES_PER_ENTITY: usize = MAX_SCRIPT_REFERENCE_GRAPH_NODES as usize;
pub const MAX_NETWORK_REFERENCE_ID: u64 = MAX_REFERENCE_ID;
pub const SCRIPT_REFERENCE_GRAPH_LIMITS: DetachedReferenceGraphLimits =
    DetachedReferenceGraphLimits::new(
        MAX_SCRIPT_REFERENCE_ROOT_OCCURRENCES,
        MAX_SCRIPT_REFERENCE_GRAPH_NODES,
        MAX_SCRIPT_REFERENCE_GRAPH_PAYLOAD_BYTES,
        MAX_SCRIPT_REFERENCE_ATTACHMENT_BYTES,
    );

const NETWORK_REFERENCE_ATTACHMENT_MAGIC: [u8; 4] = *b"ACNA";
const NETWORK_REFERENCE_ATTACHMENT_V1: u16 = 1;
const NETWORK_REFERENCE_ATTACHMENT_HEADER_BYTES: usize = 16;

#[derive(Clone, Copy, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
#[repr(transparent)]
pub struct NetworkReferenceId(NonZeroU64);

impl NetworkReferenceId {
    pub const fn new(value: u64) -> Option<Self> {
        if value > MAX_NETWORK_REFERENCE_ID {
            return None;
        }
        match NonZeroU64::new(value) {
            Some(value) => Some(Self(value)),
            None => None,
        }
    }

    pub const fn get(self) -> u64 {
        self.0.get()
    }
}

#[derive(Clone, Debug, Default, Eq, PartialEq)]
pub struct NetworkReferenceMap {
    entries: BTreeMap<NetworkReferenceId, ReferenceId>,
}

impl NetworkReferenceMap {
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn resolve(&self, network_id: NetworkReferenceId) -> Option<ReferenceId> {
        self.entries.get(&network_id).copied()
    }

    pub fn retain_present(&mut self, table: &ScriptReferenceTable) {
        self.entries
            .retain(|_, local_id| table.get(*local_id).is_some());
    }

    pub fn retain_reachable(&mut self, mark: &ReferenceMark) {
        self.entries
            .retain(|_, local_id| mark.is_reachable(*local_id));
    }
}

#[derive(Clone, Debug)]
pub struct NetworkReferenceApplyContext {
    mappings: NetworkReferenceMap,
    definitions: BTreeMap<NetworkReferenceId, NetworkReferenceDefinition>,
}

impl NetworkReferenceApplyContext {
    pub fn new(mappings: NetworkReferenceMap) -> Self {
        Self {
            mappings,
            definitions: BTreeMap::new(),
        }
    }

    pub fn mappings(&self) -> &NetworkReferenceMap {
        &self.mappings
    }

    pub fn mappings_mut(&mut self) -> &mut NetworkReferenceMap {
        &mut self.mappings
    }

    pub fn into_mappings(self) -> NetworkReferenceMap {
        self.mappings
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct NetworkReferenceDefinition {
    concrete_type_id: u64,
    layout_id: u64,
    payload: acacia_scripting_core::reference_table::ReferencePayload,
}

pub fn detach_script_reference_fields(
    script_schema: &ScriptRecordSchema,
    fields: &[ScriptFieldRecord],
    reference_schema: &ReferenceSchema,
    source_table: &ScriptReferenceTable,
    mut network_id_for: impl FnMut(ReferenceId) -> Option<NetworkReferenceId>,
) -> Result<DetachedScriptReferences, ScriptReferenceCompositionError> {
    let (fields, attachment) = detach_script_reference_field_parts(
        script_schema,
        fields,
        reference_schema,
        source_table,
        &mut network_id_for,
    )?;
    Ok(DetachedScriptReferences::try_new(fields, attachment)?)
}

fn detach_script_reference_field_parts(
    script_schema: &ScriptRecordSchema,
    fields: &[ScriptFieldRecord],
    reference_schema: &ReferenceSchema,
    source_table: &ScriptReferenceTable,
    network_id_for: &mut impl FnMut(ReferenceId) -> Option<NetworkReferenceId>,
) -> Result<(Vec<ScriptFieldRecord>, ScriptReferenceAttachment), ScriptReferenceCompositionError> {
    let validated = validate_reference_fields(script_schema, fields)?;
    let live_roots = collect_reference_roots(script_schema, reference_schema, &validated)?;
    let (graph, source_ids) = source_table
        .detach_reference_graph_with_sources(&live_roots, SCRIPT_REFERENCE_GRAPH_LIMITS)?;
    let network_ids = source_ids
        .into_iter()
        .map(|source_id| {
            network_id_for(source_id)
                .ok_or(ScriptReferenceCompositionError::MissingNetworkReferenceId { source_id })
        })
        .collect::<Result<Vec<_>, _>>()?;
    let mapping = live_to_detached_mapping(&live_roots, graph.roots())?;
    let detached_fields =
        remap_fields_to_detached(script_schema, reference_schema, &validated, &mapping)?;
    let detached_validated = validate_reference_fields(script_schema, &detached_fields)?;
    let final_ordinals =
        collect_reference_roots(script_schema, reference_schema, &detached_validated)?;
    validate_root_occurrences(&final_ordinals, graph.roots())?;

    let encoded = encode_network_reference_attachment(&graph, &network_ids, reference_schema)?;
    let attachment = ScriptReferenceAttachment::try_new(encoded)?;
    Ok((detached_fields, attachment))
}

pub fn resolve_script_reference_fields(
    script_schema: &ScriptRecordSchema,
    fields: &[ScriptFieldRecord],
    attachment: &ScriptReferenceAttachment,
    reference_schema: &ReferenceSchema,
    staged_table: &mut ScriptReferenceTable,
    network_mappings: &mut NetworkReferenceMap,
) -> Result<Vec<ScriptFieldRecord>, ScriptReferenceCompositionError> {
    let mut context = NetworkReferenceApplyContext::new(network_mappings.clone());
    let mut transaction = staged_table.transaction();
    let resolved = resolve_script_reference_fields_in_transaction(
        script_schema,
        fields,
        attachment,
        reference_schema,
        &mut transaction,
        &mut context,
    )?;
    transaction.commit()?;
    context.mappings_mut().retain_present(staged_table);
    *network_mappings = context.into_mappings();
    Ok(resolved)
}

pub fn resolve_script_reference_fields_in_transaction(
    script_schema: &ScriptRecordSchema,
    fields: &[ScriptFieldRecord],
    attachment: &ScriptReferenceAttachment,
    reference_schema: &ReferenceSchema,
    transaction: &mut ReferenceTableTransaction<'_>,
    context: &mut NetworkReferenceApplyContext,
) -> Result<Vec<ScriptFieldRecord>, ScriptReferenceCompositionError> {
    let validated = validate_reference_fields(script_schema, fields)?;
    let wire_roots = collect_reference_roots(script_schema, reference_schema, &validated)?;
    let (graph, network_ids) =
        decode_network_reference_attachment(attachment.bytes(), reference_schema)?;
    validate_root_occurrences(&wire_roots, graph.roots())?;

    let prepared_roots = prepare_network_reference_graph(
        &graph,
        &network_ids,
        reference_schema,
        transaction,
        context,
    )?;
    if prepared_roots.len() != wire_roots.len() {
        return Err(ScriptReferenceCompositionError::RootCountMismatch {
            fields: wire_roots.len(),
            graph: prepared_roots.len(),
        });
    }
    let local_ids = network_ids
        .iter()
        .enumerate()
        .map(|(index, network_id)| {
            let ordinal = u64::try_from(index + 1)
                .map_err(|_| ScriptReferenceCompositionError::AttachmentLengthOverflow)?;
            let local_id = context.mappings.resolve(*network_id).ok_or(
                ScriptReferenceCompositionError::MissingMappedNetworkReference {
                    network_id: *network_id,
                },
            )?;
            Ok((ordinal, local_id))
        })
        .collect::<Result<BTreeMap<_, _>, ScriptReferenceCompositionError>>()?;
    let mut resolved = Vec::with_capacity(validated.len());
    for field in validated {
        let bytes = reference_schema.remap_reference_field_payload(
            SerializedTypeOwnerKind::Script,
            script_schema.script_type_id().get(),
            field.schema.canonical_name(),
            reference_field_storage(field.schema.storage()),
            field.record.bytes(),
            |detached| {
                if detached.is_null() {
                    return Ok(ReferenceId::NULL);
                }
                local_ids.get(&detached.get()).copied().ok_or_else(|| {
                    ReferenceTableError::InvalidSchema(format!(
                        "script reference field targets absent detached ordinal {}",
                        detached.get()
                    ))
                })
            },
        )?;
        resolved.push(ScriptFieldRecord::try_new(
            field.record.field_id().get(),
            field.record.storage(),
            field.record.policy(),
            bytes,
        )?);
    }
    Ok(resolved)
}

#[derive(Debug, Error, Eq, PartialEq)]
pub enum ScriptReferenceCompositionError {
    #[error(transparent)]
    Script(#[from] ScriptReplicationError),
    #[error(transparent)]
    FieldRemap(#[from] ReferenceFieldRemapError),
    #[error(transparent)]
    Graph(#[from] DetachedReferenceGraphError),
    #[error(transparent)]
    ReferenceTable(#[from] ReferenceTableError),
    #[error("script schema has no replicated reference-bearing fields")]
    NoReferenceFields,
    #[error("reference {source_id:?} has no stable opaque network identity")]
    MissingNetworkReferenceId { source_id: ReferenceId },
    #[error("network reference attachment has invalid magic")]
    InvalidAttachmentMagic,
    #[error(
        "network reference attachment: unsupported version {0}; expected {NETWORK_REFERENCE_ATTACHMENT_V1}"
    )]
    UnsupportedAttachmentVersion(u16),
    #[error("network reference attachment flags {0:#06x} are unsupported")]
    UnsupportedAttachmentFlags(u16),
    #[error("network reference attachment ended before its declared payload")]
    UnexpectedEndOfAttachment,
    #[error("network reference attachment contains {actual} trailing bytes")]
    TrailingAttachmentBytes { actual: usize },
    #[error("network reference attachment length overflowed")]
    AttachmentLengthOverflow,
    #[error("network reference identity must be nonzero")]
    ZeroNetworkReferenceId,
    #[error("network reference identity {actual} exceeds the maximum {maximum}")]
    NetworkReferenceIdOutOfRange { actual: u64, maximum: u64 },
    #[error("network reference attachment contains duplicate identity {network_id:?}")]
    DuplicateNetworkReferenceId { network_id: NetworkReferenceId },
    #[error("network reference attachment has {ids} identities for {nodes} graph nodes")]
    NetworkReferenceCountMismatch { ids: usize, nodes: usize },
    #[error("network reference state uses {actual} identities, exceeding the limit {limit}")]
    NetworkReferenceLimit { limit: usize, actual: usize },
    #[error("network reference {network_id:?} has conflicting definitions in one apply")]
    ConflictingNetworkReferenceDefinition { network_id: NetworkReferenceId },
    #[error(
        "network reference {network_id:?} changed concrete type from {expected:#018x} to {actual:#018x}"
    )]
    NetworkReferenceTypeConflict {
        network_id: NetworkReferenceId,
        expected: u64,
        actual: u64,
    },
    #[error("network reference {network_id:?} maps to absent local reference {local_id:?}")]
    StaleNetworkReferenceMapping {
        network_id: NetworkReferenceId,
        local_id: ReferenceId,
    },
    #[error("network reference {network_id:?} has no staged local identity")]
    MissingMappedNetworkReference { network_id: NetworkReferenceId },
    #[error("reference field count mismatch: expected {expected}, got {actual}")]
    ReferenceFieldCountMismatch { expected: usize, actual: usize },
    #[error("reference field identity mismatch: expected {expected}, got {actual}")]
    FieldIdentityMismatch {
        expected: NonZeroU32,
        actual: NonZeroU32,
    },
    #[error("reference field {field_id} storage mismatch: expected {expected:?}, got {actual:?}")]
    FieldStorageMismatch {
        field_id: NonZeroU32,
        expected: ScriptFieldStorage,
        actual: ScriptFieldStorage,
    },
    #[error(
        "reference field {field_id} prediction policy mismatch: expected {expected_predict}, got {actual_predict}"
    )]
    FieldPolicyMismatch {
        field_id: NonZeroU32,
        expected_predict: bool,
        actual_predict: bool,
    },
    #[error("reference field {field_id} byte size mismatch: expected {expected}, got {actual}")]
    FieldSizeMismatch {
        field_id: NonZeroU32,
        expected: usize,
        actual: usize,
    },
    #[error("reference root count mismatch: fields contain {fields}, graph contains {graph}")]
    RootCountMismatch { fields: usize, graph: usize },
    #[error("reference root nullability differs between selected fields and detached graph")]
    RootNullabilityMismatch,
    #[error("reference root alias mapping is inconsistent")]
    InconsistentRootAlias,
    #[error("detached reference root ordinal {ordinal} is absent or outside the wire range")]
    DetachedRootOutOfRange { ordinal: u64 },
    #[error(
        "reference root ordinal {ordinal} occurs {fields} times in fields and {graph} times in the graph"
    )]
    RootOccurrenceMismatch {
        ordinal: u32,
        fields: usize,
        graph: usize,
    },
}

#[cfg(test)]
#[path = "../tests/replication/script_reference/mod.rs"]
mod tests;
