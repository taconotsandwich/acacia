use std::collections::{BTreeMap, BTreeSet};
use std::num::{NonZeroU32, NonZeroU64};

use acacia_scripting_core::field_map::SerializedTypeOwnerKind;
use acacia_scripting_core::reference_table::{
    DetachedReferenceGraph, DetachedReferenceGraphError, DetachedReferenceGraphLimits,
    DetachedReferenceId, ReferenceFieldRemapError, ReferenceFieldStorage, ReferenceId,
    ReferenceMark, ReferenceSchema, ReferenceTableError, ReferenceTableTransaction,
    ScriptReferenceTable, MAX_REFERENCE_ID,
};
use thiserror::Error;

use super::script::{
    DetachedScriptReferences, ScriptFieldRecord, ScriptFieldSchema, ScriptFieldStorage,
    ScriptRecordSchema, ScriptReferenceAttachment, ScriptReplicationError,
    MAX_SCRIPT_REFERENCE_ATTACHMENT_BYTES,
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
const NETWORK_REFERENCE_ATTACHMENT_VERSION: u16 = 1;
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
            field.record.predict(),
            bytes,
        )?);
    }
    Ok(resolved)
}

fn encode_network_reference_attachment(
    graph: &DetachedReferenceGraph,
    network_ids: &[NetworkReferenceId],
    reference_schema: &ReferenceSchema,
) -> Result<Vec<u8>, ScriptReferenceCompositionError> {
    validate_network_reference_ids(network_ids, graph.nodes().len())?;
    let graph_bytes = graph.encode(reference_schema, SCRIPT_REFERENCE_GRAPH_LIMITS)?;
    let node_count = u32::try_from(network_ids.len())
        .map_err(|_| ScriptReferenceCompositionError::AttachmentLengthOverflow)?;
    let graph_length = u32::try_from(graph_bytes.len())
        .map_err(|_| ScriptReferenceCompositionError::AttachmentLengthOverflow)?;
    let total = NETWORK_REFERENCE_ATTACHMENT_HEADER_BYTES
        .checked_add(
            network_ids
                .len()
                .checked_mul(std::mem::size_of::<u64>())
                .ok_or(ScriptReferenceCompositionError::AttachmentLengthOverflow)?,
        )
        .and_then(|total| total.checked_add(graph_bytes.len()))
        .ok_or(ScriptReferenceCompositionError::AttachmentLengthOverflow)?;
    if total > MAX_SCRIPT_REFERENCE_ATTACHMENT_BYTES {
        return Err(ScriptReplicationError::ReferenceAttachmentLimit { actual: total }.into());
    }
    let mut encoded = Vec::with_capacity(total);
    encoded.extend_from_slice(&NETWORK_REFERENCE_ATTACHMENT_MAGIC);
    encoded.extend_from_slice(&NETWORK_REFERENCE_ATTACHMENT_VERSION.to_le_bytes());
    encoded.extend_from_slice(&0u16.to_le_bytes());
    encoded.extend_from_slice(&node_count.to_le_bytes());
    encoded.extend_from_slice(&graph_length.to_le_bytes());
    for network_id in network_ids {
        encoded.extend_from_slice(&network_id.get().to_le_bytes());
    }
    encoded.extend_from_slice(&graph_bytes);
    Ok(encoded)
}

fn decode_network_reference_attachment(
    bytes: &[u8],
    reference_schema: &ReferenceSchema,
) -> Result<(DetachedReferenceGraph, Vec<NetworkReferenceId>), ScriptReferenceCompositionError> {
    if bytes.len() > MAX_SCRIPT_REFERENCE_ATTACHMENT_BYTES {
        return Err(ScriptReplicationError::ReferenceAttachmentLimit {
            actual: bytes.len(),
        }
        .into());
    }
    if bytes.len() < NETWORK_REFERENCE_ATTACHMENT_HEADER_BYTES {
        return Err(ScriptReferenceCompositionError::UnexpectedEndOfAttachment);
    }
    if bytes[..4] != NETWORK_REFERENCE_ATTACHMENT_MAGIC {
        return Err(ScriptReferenceCompositionError::InvalidAttachmentMagic);
    }
    let version = u16::from_le_bytes([bytes[4], bytes[5]]);
    if version != NETWORK_REFERENCE_ATTACHMENT_VERSION {
        return Err(ScriptReferenceCompositionError::UnsupportedAttachmentVersion(version));
    }
    let flags = u16::from_le_bytes([bytes[6], bytes[7]]);
    if flags != 0 {
        return Err(ScriptReferenceCompositionError::UnsupportedAttachmentFlags(
            flags,
        ));
    }
    let node_count = u32::from_le_bytes(bytes[8..12].try_into().expect("fixed header")) as usize;
    if node_count > MAX_NETWORK_REFERENCES_PER_ENTITY {
        return Err(ScriptReferenceCompositionError::NetworkReferenceLimit {
            limit: MAX_NETWORK_REFERENCES_PER_ENTITY,
            actual: node_count,
        });
    }
    let graph_length = u32::from_le_bytes(bytes[12..16].try_into().expect("fixed header")) as usize;
    let ids_length = node_count
        .checked_mul(std::mem::size_of::<u64>())
        .ok_or(ScriptReferenceCompositionError::AttachmentLengthOverflow)?;
    let graph_start = NETWORK_REFERENCE_ATTACHMENT_HEADER_BYTES
        .checked_add(ids_length)
        .ok_or(ScriptReferenceCompositionError::AttachmentLengthOverflow)?;
    let expected = graph_start
        .checked_add(graph_length)
        .ok_or(ScriptReferenceCompositionError::AttachmentLengthOverflow)?;
    if expected > bytes.len() {
        return Err(ScriptReferenceCompositionError::UnexpectedEndOfAttachment);
    }
    if expected < bytes.len() {
        return Err(ScriptReferenceCompositionError::TrailingAttachmentBytes {
            actual: bytes.len() - expected,
        });
    }
    let mut network_ids = Vec::with_capacity(node_count);
    for chunk in bytes[NETWORK_REFERENCE_ATTACHMENT_HEADER_BYTES..graph_start].chunks_exact(8) {
        let raw = u64::from_le_bytes(chunk.try_into().expect("eight-byte network ID"));
        if raw == 0 {
            return Err(ScriptReferenceCompositionError::ZeroNetworkReferenceId);
        }
        let network_id = NetworkReferenceId::new(raw).ok_or(
            ScriptReferenceCompositionError::NetworkReferenceIdOutOfRange {
                actual: raw,
                maximum: MAX_NETWORK_REFERENCE_ID,
            },
        )?;
        network_ids.push(network_id);
    }
    let graph = DetachedReferenceGraph::decode(
        &bytes[graph_start..],
        reference_schema,
        SCRIPT_REFERENCE_GRAPH_LIMITS,
    )?;
    validate_network_reference_ids(&network_ids, graph.nodes().len())?;
    Ok((graph, network_ids))
}

fn validate_network_reference_ids(
    network_ids: &[NetworkReferenceId],
    node_count: usize,
) -> Result<(), ScriptReferenceCompositionError> {
    if network_ids.len() != node_count {
        return Err(
            ScriptReferenceCompositionError::NetworkReferenceCountMismatch {
                ids: network_ids.len(),
                nodes: node_count,
            },
        );
    }
    if network_ids.len() > MAX_NETWORK_REFERENCES_PER_ENTITY {
        return Err(ScriptReferenceCompositionError::NetworkReferenceLimit {
            limit: MAX_NETWORK_REFERENCES_PER_ENTITY,
            actual: network_ids.len(),
        });
    }
    let mut unique = BTreeSet::new();
    for network_id in network_ids {
        if !unique.insert(*network_id) {
            return Err(
                ScriptReferenceCompositionError::DuplicateNetworkReferenceId {
                    network_id: *network_id,
                },
            );
        }
    }
    Ok(())
}

fn prepare_network_reference_graph(
    graph: &DetachedReferenceGraph,
    network_ids: &[NetworkReferenceId],
    reference_schema: &ReferenceSchema,
    transaction: &mut ReferenceTableTransaction<'_>,
    context: &mut NetworkReferenceApplyContext,
) -> Result<Vec<ReferenceId>, ScriptReferenceCompositionError> {
    validate_network_reference_ids(network_ids, graph.nodes().len())?;
    for (node, network_id) in graph.nodes().iter().zip(network_ids) {
        let payload = remap_graph_payload(
            node.payload(),
            node.concrete_type_id(),
            |ordinal| {
                let target = network_id_for_ordinal(network_ids, ordinal)?;
                ReferenceId::new(target.get())
            },
            reference_schema,
        )?;
        let definition = NetworkReferenceDefinition {
            concrete_type_id: node.concrete_type_id(),
            layout_id: node.layout_id(),
            payload,
        };
        if let Some(previous) = context.definitions.get(network_id) {
            if previous != &definition {
                return Err(
                    ScriptReferenceCompositionError::ConflictingNetworkReferenceDefinition {
                        network_id: *network_id,
                    },
                );
            }
        } else {
            context.definitions.insert(*network_id, definition);
        }
    }

    let additional = network_ids
        .iter()
        .filter(|network_id| context.mappings.resolve(**network_id).is_none())
        .count();
    let next_len = context
        .mappings
        .len()
        .checked_add(additional)
        .ok_or(ScriptReferenceCompositionError::AttachmentLengthOverflow)?;
    if next_len > MAX_NETWORK_REFERENCES_PER_ENTITY {
        return Err(ScriptReferenceCompositionError::NetworkReferenceLimit {
            limit: MAX_NETWORK_REFERENCES_PER_ENTITY,
            actual: next_len,
        });
    }

    for (network_id, node) in network_ids.iter().zip(graph.nodes()) {
        if let Some(local_id) = context.mappings.resolve(*network_id) {
            let entry = transaction.get(local_id).ok_or(
                ScriptReferenceCompositionError::StaleNetworkReferenceMapping {
                    network_id: *network_id,
                    local_id,
                },
            )?;
            if entry.concrete_type_id() != node.concrete_type_id() {
                return Err(
                    ScriptReferenceCompositionError::NetworkReferenceTypeConflict {
                        network_id: *network_id,
                        expected: entry.concrete_type_id(),
                        actual: node.concrete_type_id(),
                    },
                );
            }
        } else {
            let local_id = transaction.create(node.concrete_type_id())?;
            context.mappings.entries.insert(*network_id, local_id);
        }
    }

    for (node, network_id) in graph.nodes().iter().zip(network_ids) {
        let payload = remap_graph_payload(
            node.payload(),
            node.concrete_type_id(),
            |ordinal| {
                let target = network_id_for_ordinal(network_ids, ordinal)?;
                context.mappings.resolve(target).ok_or_else(|| {
                    ReferenceTableError::InvalidSchema(format!(
                        "network reference {} has no staged local identity",
                        target.get()
                    ))
                })
            },
            reference_schema,
        )?;
        let local_id = context.mappings.resolve(*network_id).ok_or(
            ScriptReferenceCompositionError::MissingMappedNetworkReference {
                network_id: *network_id,
            },
        )?;
        transaction.replace_payload(local_id, payload)?;
    }

    graph
        .roots()
        .iter()
        .map(|root| {
            if root.is_null() {
                return Ok(ReferenceId::NULL);
            }
            let network_id =
                network_id_for_ordinal(network_ids, ReferenceId::new(u64::from(root.get()))?)?;
            context.mappings.resolve(network_id).ok_or(
                ScriptReferenceCompositionError::MissingMappedNetworkReference { network_id },
            )
        })
        .collect()
}

fn remap_graph_payload(
    payload: &acacia_scripting_core::reference_table::ReferencePayload,
    concrete_type_id: u64,
    mut remap: impl FnMut(ReferenceId) -> Result<ReferenceId, ReferenceTableError>,
    reference_schema: &ReferenceSchema,
) -> Result<acacia_scripting_core::reference_table::ReferencePayload, ReferenceTableError> {
    reference_schema.remap_owner_payload_references(
        SerializedTypeOwnerKind::Reference,
        concrete_type_id,
        payload,
        |target| {
            if target.is_null() {
                Ok(ReferenceId::NULL)
            } else {
                remap(target)
            }
        },
    )
}

fn network_id_for_ordinal(
    network_ids: &[NetworkReferenceId],
    ordinal: ReferenceId,
) -> Result<NetworkReferenceId, ReferenceTableError> {
    let index = usize::try_from(ordinal.get().saturating_sub(1)).map_err(|_| {
        ReferenceTableError::InvalidSchema(format!(
            "detached reference ordinal {} is outside the local platform range",
            ordinal.get()
        ))
    })?;
    network_ids.get(index).copied().ok_or_else(|| {
        ReferenceTableError::InvalidSchema(format!(
            "detached reference ordinal {} exceeds {} nodes",
            ordinal.get(),
            network_ids.len()
        ))
    })
}

#[derive(Clone, Copy)]
struct ValidatedReferenceField<'a> {
    schema: &'a ScriptFieldSchema,
    record: &'a ScriptFieldRecord,
}

fn validate_reference_fields<'a>(
    script_schema: &'a ScriptRecordSchema,
    fields: &'a [ScriptFieldRecord],
) -> Result<Vec<ValidatedReferenceField<'a>>, ScriptReferenceCompositionError> {
    let expected = script_schema
        .fields()
        .iter()
        .filter(|field| field.contains_reference_ordinals())
        .collect::<Vec<_>>();
    if expected.is_empty() {
        return Err(ScriptReferenceCompositionError::NoReferenceFields);
    }
    if fields.len() != expected.len() {
        return Err(
            ScriptReferenceCompositionError::ReferenceFieldCountMismatch {
                expected: expected.len(),
                actual: fields.len(),
            },
        );
    }
    expected
        .into_iter()
        .zip(fields)
        .map(|(schema, record)| {
            if schema.field_id() != record.field_id() {
                return Err(ScriptReferenceCompositionError::FieldIdentityMismatch {
                    expected: schema.field_id(),
                    actual: record.field_id(),
                });
            }
            if schema.storage() != record.storage() {
                return Err(ScriptReferenceCompositionError::FieldStorageMismatch {
                    field_id: record.field_id(),
                    expected: schema.storage(),
                    actual: record.storage(),
                });
            }
            if schema.predict() != record.predict() {
                return Err(ScriptReferenceCompositionError::FieldPolicyMismatch {
                    field_id: record.field_id(),
                    expected_predict: schema.predict(),
                    actual_predict: record.predict(),
                });
            }
            if let Some(expected) = schema.fixed_size() {
                if record.bytes().len() != expected {
                    return Err(ScriptReferenceCompositionError::FieldSizeMismatch {
                        field_id: record.field_id(),
                        expected,
                        actual: record.bytes().len(),
                    });
                }
            }
            Ok(ValidatedReferenceField { schema, record })
        })
        .collect()
}

fn collect_reference_roots(
    script_schema: &ScriptRecordSchema,
    reference_schema: &ReferenceSchema,
    fields: &[ValidatedReferenceField<'_>],
) -> Result<Vec<ReferenceId>, ScriptReferenceCompositionError> {
    let mut roots = Vec::new();
    for field in fields {
        reference_schema.remap_reference_field_payload(
            SerializedTypeOwnerKind::Script,
            script_schema.script_type_id().get(),
            field.schema.canonical_name(),
            reference_field_storage(field.schema.storage()),
            field.record.bytes(),
            |root| {
                if roots.len() >= MAX_SCRIPT_REFERENCE_ROOT_OCCURRENCES as usize {
                    return Err(ReferenceTableError::InvalidSchema(format!(
                        "script reference root occurrence count exceeds {MAX_SCRIPT_REFERENCE_ROOT_OCCURRENCES}"
                    )));
                }
                roots.push(root);
                Ok(root)
            },
        )?;
    }
    Ok(roots)
}

fn remap_fields_to_detached(
    script_schema: &ScriptRecordSchema,
    reference_schema: &ReferenceSchema,
    fields: &[ValidatedReferenceField<'_>],
    mapping: &BTreeMap<ReferenceId, DetachedReferenceId>,
) -> Result<Vec<ScriptFieldRecord>, ScriptReferenceCompositionError> {
    fields
        .iter()
        .map(|field| {
            let bytes = reference_schema.remap_reference_field_payload(
                SerializedTypeOwnerKind::Script,
                script_schema.script_type_id().get(),
                field.schema.canonical_name(),
                reference_field_storage(field.schema.storage()),
                field.record.bytes(),
                |live| {
                    if live.is_null() {
                        return Ok(ReferenceId::NULL);
                    }
                    let detached = mapping.get(&live).copied().ok_or_else(|| {
                        ReferenceTableError::InvalidSchema(format!(
                            "selected script reference RID {} is absent from its detached graph",
                            live.get()
                        ))
                    })?;
                    ReferenceId::new(u64::from(detached.get()))
                },
            )?;
            Ok(ScriptFieldRecord::try_new(
                field.record.field_id().get(),
                field.record.storage(),
                field.record.predict(),
                bytes,
            )?)
        })
        .collect()
}

fn live_to_detached_mapping(
    live_roots: &[ReferenceId],
    detached_roots: &[DetachedReferenceId],
) -> Result<BTreeMap<ReferenceId, DetachedReferenceId>, ScriptReferenceCompositionError> {
    if live_roots.len() != detached_roots.len() {
        return Err(ScriptReferenceCompositionError::RootCountMismatch {
            fields: live_roots.len(),
            graph: detached_roots.len(),
        });
    }
    let mut mapping = BTreeMap::new();
    let mut reverse = BTreeMap::new();
    for (live, detached) in live_roots.iter().zip(detached_roots) {
        if live.is_null() != detached.is_null() {
            return Err(ScriptReferenceCompositionError::RootNullabilityMismatch);
        }
        if live.is_null() {
            continue;
        }
        if let Some(previous) = mapping.insert(*live, *detached) {
            if previous != *detached {
                return Err(ScriptReferenceCompositionError::InconsistentRootAlias);
            }
        }
        if let Some(previous) = reverse.insert(detached.get(), *live) {
            if previous != *live {
                return Err(ScriptReferenceCompositionError::InconsistentRootAlias);
            }
        }
    }
    Ok(mapping)
}

fn validate_root_occurrences(
    field_roots: &[ReferenceId],
    graph_roots: &[DetachedReferenceId],
) -> Result<(), ScriptReferenceCompositionError> {
    if field_roots.len() != graph_roots.len() {
        return Err(ScriptReferenceCompositionError::RootCountMismatch {
            fields: field_roots.len(),
            graph: graph_roots.len(),
        });
    }
    let mut field_counts = BTreeMap::<u32, usize>::new();
    for field in field_roots {
        let ordinal = u32::try_from(field.get()).map_err(|_| {
            ScriptReferenceCompositionError::DetachedRootOutOfRange {
                ordinal: field.get(),
            }
        })?;
        *field_counts.entry(ordinal).or_default() += 1;
    }
    let mut graph_counts = BTreeMap::<u32, usize>::new();
    for graph in graph_roots {
        *graph_counts.entry(graph.get()).or_default() += 1;
    }
    for ordinal in field_counts.keys().chain(graph_counts.keys()) {
        let fields = field_counts.get(ordinal).copied().unwrap_or(0);
        let graph = graph_counts.get(ordinal).copied().unwrap_or(0);
        if fields != graph {
            return Err(ScriptReferenceCompositionError::RootOccurrenceMismatch {
                ordinal: *ordinal,
                fields,
                graph,
            });
        }
    }
    Ok(())
}

const fn reference_field_storage(storage: ScriptFieldStorage) -> ReferenceFieldStorage {
    match storage {
        ScriptFieldStorage::Fixed => ReferenceFieldStorage::Fixed,
        ScriptFieldStorage::Dynamic => ReferenceFieldStorage::Dynamic,
    }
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
    #[error("network reference attachment version {0} is unsupported")]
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
mod tests {
    use std::collections::BTreeSet;
    use std::sync::Arc;

    use acacia_scripting_core::field_map::{
        seal_field_map_metadata_layout_fingerprints, DynamicFieldDefault, DynamicFieldEntry,
        DynamicFieldKind, DynamicReferenceRole, FieldBlobEntry, FieldEntry, FieldMapMetadata,
        FieldMapResource, ReferenceBinding, ReferenceContract, ReferenceContractId,
        ReferenceFieldRole, ReferenceImplementer, ReferenceTypeEntry, ReplicationPolicy,
        DYNAMIC_TAG_I32, FIELD_TAG_REFERENCE_RID,
    };
    use acacia_scripting_core::{CallbackMask, GCHandle, ScriptTypeId, ScriptTypeMap};

    use super::*;
    use crate::replication::script::discover_script_replication_catalog;

    const SCRIPT_TYPE_ID: u64 = 0x1020_3040_5060_7080;
    const REFERENCE_TYPE_ID: u64 = 0xa1;

    fn field_blob(
        type_id: u64,
        blob_size: u32,
        blob_alignment: u32,
        fields: Vec<FieldEntry>,
        dynamic_fields: Vec<DynamicFieldEntry>,
        dynamic_defaults: Vec<DynamicFieldDefault>,
    ) -> FieldBlobEntry {
        FieldBlobEntry {
            network_schema_id: 0,
            type_id,
            layout_fingerprint: 0,
            type_aliases: Vec::new(),
            blob_size,
            blob_alignment,
            fields,
            dynamic_fields,
            default_blob: vec![0; blob_size as usize],
            dynamic_defaults,
        }
    }

    fn fixture() -> (ScriptRecordSchema, Arc<ReferenceSchema>) {
        let script = field_blob(
            SCRIPT_TYPE_ID,
            16,
            8,
            vec![
                FieldEntry {
                    replication: ReplicationPolicy::replicated(true),
                    type_tag: FIELD_TAG_REFERENCE_RID,
                    ecs_offset: 0,
                    name: "Root".to_owned(),
                    aliases: Vec::new(),
                },
                FieldEntry {
                    replication: ReplicationPolicy::NONE,
                    type_tag: DYNAMIC_TAG_I32,
                    ecs_offset: 8,
                    name: "LocalOnly".to_owned(),
                    aliases: Vec::new(),
                },
            ],
            vec![DynamicFieldEntry {
                replication: ReplicationPolicy::replicated(false),
                kind: DynamicFieldKind::List,
                element_tag: FIELD_TAG_REFERENCE_RID,
                key_tag: 0,
                value_tag: 0,
                name: "Links".to_owned(),
                aliases: Vec::new(),
                element_layout: Vec::new(),
                key_layout: Vec::new(),
                value_layout: Vec::new(),
            }],
            vec![DynamicFieldDefault {
                name: "Links".to_owned(),
                bytes: 0i32.to_le_bytes().to_vec(),
            }],
        );
        let reference = ReferenceTypeEntry {
            full_name: "Game.ReferenceA".to_owned(),
            factory_eligible: true,
            field_blob: field_blob(
                REFERENCE_TYPE_ID,
                8,
                8,
                vec![FieldEntry {
                    replication: ReplicationPolicy::NONE,
                    type_tag: FIELD_TAG_REFERENCE_RID,
                    ecs_offset: 0,
                    name: "Next".to_owned(),
                    aliases: Vec::new(),
                }],
                Vec::new(),
                Vec::new(),
            ),
        };
        let metadata = seal_field_map_metadata_layout_fingerprints(FieldMapMetadata {
            script_types: vec![script],
            reference_types: vec![reference],
            reference_contracts: vec![ReferenceContract {
                declared_type: "Game.ReferenceA".to_owned(),
                implementers: vec![ReferenceImplementer {
                    full_name: "Game.ReferenceA".to_owned(),
                    type_id: REFERENCE_TYPE_ID,
                }],
            }],
            reference_bindings: vec![
                ReferenceBinding {
                    owner_kind: SerializedTypeOwnerKind::Script,
                    owner_type_id: SCRIPT_TYPE_ID,
                    field_name: "Root".to_owned(),
                    role: ReferenceFieldRole::Fixed,
                    contract_id: ReferenceContractId(0),
                },
                ReferenceBinding {
                    owner_kind: SerializedTypeOwnerKind::Script,
                    owner_type_id: SCRIPT_TYPE_ID,
                    field_name: "Links".to_owned(),
                    role: ReferenceFieldRole::Dynamic {
                        role: DynamicReferenceRole::Element,
                        aggregate_path: None,
                    },
                    contract_id: ReferenceContractId(0),
                },
                ReferenceBinding {
                    owner_kind: SerializedTypeOwnerKind::Reference,
                    owner_type_id: REFERENCE_TYPE_ID,
                    field_name: "Next".to_owned(),
                    role: ReferenceFieldRole::Fixed,
                    contract_id: ReferenceContractId(0),
                },
            ],
        })
        .unwrap();
        let script = metadata.script_types[0].clone();
        let field_map = FieldMapResource::from_metadata(metadata);
        let mut script_types = ScriptTypeMap::new();
        script_types.register(
            ScriptTypeId(SCRIPT_TYPE_ID),
            "Game.NetworkScript".to_owned(),
            script.layout_fingerprint,
            CallbackMask::NONE,
        );
        script_types.register_field_blob(
            ScriptTypeId(SCRIPT_TYPE_ID),
            script.blob_size as usize,
            script.blob_alignment as usize,
            script.blob_size as usize,
        );
        let catalog = discover_script_replication_catalog(&field_map, &script_types).unwrap();
        (
            catalog.record(SCRIPT_TYPE_ID).unwrap().clone(),
            field_map.reference_schema(),
        )
    }

    fn source_cycle(
        schema: Arc<ReferenceSchema>,
    ) -> (ScriptReferenceTable, ReferenceId, ReferenceId) {
        let mut table = ScriptReferenceTable::new(schema);
        let mut transaction = table.transaction();
        let first = transaction.create(REFERENCE_TYPE_ID).unwrap();
        let second = transaction.create(REFERENCE_TYPE_ID).unwrap();
        transaction
            .replace_fixed(first, second.get().to_le_bytes().to_vec())
            .unwrap();
        transaction
            .replace_fixed(second, first.get().to_le_bytes().to_vec())
            .unwrap();
        transaction.commit().unwrap();
        table
            .try_install_gc_handle(first, GCHandle(0x1111))
            .unwrap();
        table
            .try_install_gc_handle(second, GCHandle(0x2222))
            .unwrap();
        (table, first, second)
    }

    fn source_fields(
        schema: &ScriptRecordSchema,
        first: ReferenceId,
        second: ReferenceId,
    ) -> Vec<ScriptFieldRecord> {
        schema
            .fields()
            .iter()
            .filter(|field| field.contains_reference_ordinals())
            .map(|field| {
                let bytes = match field.storage() {
                    ScriptFieldStorage::Fixed => first.get().to_le_bytes().to_vec(),
                    ScriptFieldStorage::Dynamic => {
                        let mut bytes = Vec::new();
                        bytes.extend_from_slice(&3i32.to_le_bytes());
                        bytes.extend_from_slice(&first.get().to_le_bytes());
                        bytes.extend_from_slice(&second.get().to_le_bytes());
                        bytes.extend_from_slice(&first.get().to_le_bytes());
                        bytes
                    }
                };
                ScriptFieldRecord::try_new(
                    field.field_id().get(),
                    field.storage(),
                    field.predict(),
                    bytes,
                )
                .unwrap()
            })
            .collect()
    }

    fn fixed_target(table: &ScriptReferenceTable, id: ReferenceId) -> ReferenceId {
        let bytes: [u8; 8] = table.get(id).unwrap().fixed().try_into().unwrap();
        ReferenceId::new(u64::from_le_bytes(bytes)).unwrap()
    }

    fn stable_network_id(source_id: ReferenceId) -> Option<NetworkReferenceId> {
        NetworkReferenceId::new(source_id.get() + 100)
    }

    #[test]
    fn script_reference_round_trip_preserves_fixed_dynamic_aliases_and_cycles() {
        let (script_schema, reference_schema) = fixture();
        let (source, first, second) = source_cycle(Arc::clone(&reference_schema));
        let source_fields = source_fields(&script_schema, first, second);
        let (detached_fields, attachment) = detach_script_reference_field_parts(
            &script_schema,
            &source_fields,
            &reference_schema,
            &source,
            &mut stable_network_id,
        )
        .unwrap();
        assert!(attachment.bytes().len() <= MAX_SCRIPT_REFERENCE_ATTACHMENT_BYTES);

        let mut destination = ScriptReferenceTable::new(Arc::clone(&reference_schema));
        for _ in 0..4 {
            destination.create(REFERENCE_TYPE_ID).unwrap();
        }
        let resolved = resolve_script_reference_fields(
            &script_schema,
            &detached_fields,
            &attachment,
            &reference_schema,
            &mut destination,
            &mut NetworkReferenceMap::default(),
        )
        .unwrap();
        let validated = validate_reference_fields(&script_schema, &resolved).unwrap();
        let roots = collect_reference_roots(&script_schema, &reference_schema, &validated).unwrap();
        let unique = roots
            .iter()
            .filter(|root| !root.is_null())
            .copied()
            .collect::<BTreeSet<_>>();
        assert_eq!(unique.len(), 2);
        assert!(unique.iter().all(|id| id.get() > 4));
        assert_eq!(destination.len(), 6);
        for id in &unique {
            assert!(unique.contains(&fixed_target(&destination, *id)));
            assert_eq!(destination.get(*id).unwrap().gc_handle(), GCHandle(0));
        }
        let duplicate_count = roots.iter().filter(|root| **root == roots[0]).count();
        assert!(duplicate_count >= 2);
    }

    #[test]
    fn client_rejection_leaves_the_staged_table_unchanged() {
        let (script_schema, reference_schema) = fixture();
        let (source, first, second) = source_cycle(Arc::clone(&reference_schema));
        let source_fields = source_fields(&script_schema, first, second);
        let (detached_fields, attachment) = detach_script_reference_field_parts(
            &script_schema,
            &source_fields,
            &reference_schema,
            &source,
            &mut stable_network_id,
        )
        .unwrap();
        let mut malformed = attachment.bytes().to_vec();
        malformed[4..6].copy_from_slice(&2u16.to_le_bytes());
        let malformed = ScriptReferenceAttachment::try_new(malformed).unwrap();

        let mut destination = ScriptReferenceTable::new(Arc::clone(&reference_schema));
        destination.create(REFERENCE_TYPE_ID).unwrap();
        let revision = destination.revision();
        let graph_revision = destination.graph_revision();
        assert!(matches!(
            resolve_script_reference_fields(
                &script_schema,
                &detached_fields,
                &malformed,
                &reference_schema,
                &mut destination,
                &mut NetworkReferenceMap::default(),
            ),
            Err(ScriptReferenceCompositionError::UnsupportedAttachmentVersion(2))
        ));
        assert_eq!(destination.len(), 1);
        assert_eq!(destination.revision(), revision);
        assert_eq!(destination.graph_revision(), graph_revision);
    }

    #[test]
    fn root_occurrence_validation_allows_set_reordering_but_rejects_hidden_roots() {
        let fields = [ReferenceId::new(2).unwrap(), ReferenceId::new(1).unwrap()];
        let schema = fixture().1;
        let mut table = ScriptReferenceTable::new(schema);
        let first = table.create(REFERENCE_TYPE_ID).unwrap();
        let second = table.create(REFERENCE_TYPE_ID).unwrap();
        let graph = table
            .detach_reference_graph(&[first, second], SCRIPT_REFERENCE_GRAPH_LIMITS)
            .unwrap();
        validate_root_occurrences(&fields, graph.roots()).unwrap();
        let hidden = [graph.roots()[0], graph.roots()[0]];
        assert!(matches!(
            validate_root_occurrences(&fields, &hidden),
            Err(ScriptReferenceCompositionError::RootOccurrenceMismatch { .. })
        ));
    }

    #[test]
    fn network_identity_reuses_local_ids_across_attachments_and_later_updates() {
        let (script_schema, reference_schema) = fixture();
        let (mut source, first, second) = source_cycle(Arc::clone(&reference_schema));
        let source_fields = source_fields(&script_schema, first, second);
        let (detached_fields, attachment) = detach_script_reference_field_parts(
            &script_schema,
            &source_fields,
            &reference_schema,
            &source,
            &mut stable_network_id,
        )
        .unwrap();

        let mut destination = ScriptReferenceTable::new(Arc::clone(&reference_schema));
        let mut mappings = NetworkReferenceMap::default();
        let first_resolved = resolve_script_reference_fields(
            &script_schema,
            &detached_fields,
            &attachment,
            &reference_schema,
            &mut destination,
            &mut mappings,
        )
        .unwrap();
        let first_local = mappings.resolve(stable_network_id(first).unwrap()).unwrap();
        let second_local = mappings
            .resolve(stable_network_id(second).unwrap())
            .unwrap();
        let revision = destination.revision();
        let graph_revision = destination.graph_revision();

        let second_resolved = resolve_script_reference_fields(
            &script_schema,
            &detached_fields,
            &attachment,
            &reference_schema,
            &mut destination,
            &mut mappings,
        )
        .unwrap();
        assert_eq!(first_resolved, second_resolved);
        assert_eq!(
            mappings.resolve(stable_network_id(first).unwrap()),
            Some(first_local)
        );
        assert_eq!(
            mappings.resolve(stable_network_id(second).unwrap()),
            Some(second_local)
        );
        assert_eq!(destination.revision(), revision);
        assert_eq!(destination.graph_revision(), graph_revision);

        source
            .replace_fixed(first, ReferenceId::NULL.get().to_le_bytes().to_vec())
            .unwrap();
        let (updated_fields, updated_attachment) = detach_script_reference_field_parts(
            &script_schema,
            &source_fields,
            &reference_schema,
            &source,
            &mut stable_network_id,
        )
        .unwrap();
        resolve_script_reference_fields(
            &script_schema,
            &updated_fields,
            &updated_attachment,
            &reference_schema,
            &mut destination,
            &mut mappings,
        )
        .unwrap();
        assert_eq!(
            mappings.resolve(stable_network_id(first).unwrap()),
            Some(first_local)
        );
        assert_eq!(
            mappings.resolve(stable_network_id(second).unwrap()),
            Some(second_local)
        );
        assert_eq!(fixed_target(&destination, first_local), ReferenceId::NULL);
    }

    #[test]
    fn conflicting_network_definitions_fail_without_committing_the_table() {
        let (script_schema, reference_schema) = fixture();
        let (mut source, first, second) = source_cycle(Arc::clone(&reference_schema));
        let source_fields = source_fields(&script_schema, first, second);
        let (first_fields, first_attachment) = detach_script_reference_field_parts(
            &script_schema,
            &source_fields,
            &reference_schema,
            &source,
            &mut stable_network_id,
        )
        .unwrap();
        source
            .replace_fixed(first, ReferenceId::NULL.get().to_le_bytes().to_vec())
            .unwrap();
        let (second_fields, second_attachment) = detach_script_reference_field_parts(
            &script_schema,
            &source_fields,
            &reference_schema,
            &source,
            &mut stable_network_id,
        )
        .unwrap();

        let mut destination = ScriptReferenceTable::new(Arc::clone(&reference_schema));
        destination.create(REFERENCE_TYPE_ID).unwrap();
        let revision = destination.revision();
        let graph_revision = destination.graph_revision();
        let mut context = NetworkReferenceApplyContext::new(NetworkReferenceMap::default());
        {
            let mut transaction = destination.transaction();
            resolve_script_reference_fields_in_transaction(
                &script_schema,
                &first_fields,
                &first_attachment,
                &reference_schema,
                &mut transaction,
                &mut context,
            )
            .unwrap();
            assert!(matches!(
                resolve_script_reference_fields_in_transaction(
                    &script_schema,
                    &second_fields,
                    &second_attachment,
                    &reference_schema,
                    &mut transaction,
                    &mut context,
                ),
                Err(ScriptReferenceCompositionError::ConflictingNetworkReferenceDefinition { .. })
            ));
        }
        assert_eq!(destination.len(), 1);
        assert_eq!(destination.revision(), revision);
        assert_eq!(destination.graph_revision(), graph_revision);
    }

    #[test]
    fn network_attachment_rejects_missing_duplicate_zero_and_excess_identities() {
        let (script_schema, reference_schema) = fixture();
        let (source, first, second) = source_cycle(Arc::clone(&reference_schema));
        let source_fields = source_fields(&script_schema, first, second);
        assert!(matches!(
            detach_script_reference_field_parts(
                &script_schema,
                &source_fields,
                &reference_schema,
                &source,
                &mut |_| None,
            ),
            Err(ScriptReferenceCompositionError::MissingNetworkReferenceId { .. })
        ));
        let (_, attachment) = detach_script_reference_field_parts(
            &script_schema,
            &source_fields,
            &reference_schema,
            &source,
            &mut stable_network_id,
        )
        .unwrap();

        let mut duplicate = attachment.bytes().to_vec();
        let first_id = duplicate[16..24].to_vec();
        duplicate[24..32].copy_from_slice(&first_id);
        assert!(matches!(
            decode_network_reference_attachment(&duplicate, &reference_schema),
            Err(ScriptReferenceCompositionError::DuplicateNetworkReferenceId { .. })
        ));

        let mut zero = attachment.bytes().to_vec();
        zero[16..24].fill(0);
        assert!(matches!(
            decode_network_reference_attachment(&zero, &reference_schema),
            Err(ScriptReferenceCompositionError::ZeroNetworkReferenceId)
        ));

        assert!(NetworkReferenceId::new(MAX_NETWORK_REFERENCE_ID).is_some());
        assert!(NetworkReferenceId::new(MAX_NETWORK_REFERENCE_ID + 1).is_none());
        let mut out_of_range = attachment.bytes().to_vec();
        out_of_range[16..24].copy_from_slice(&u64::MAX.to_le_bytes());
        assert!(matches!(
            decode_network_reference_attachment(&out_of_range, &reference_schema),
            Err(
                ScriptReferenceCompositionError::NetworkReferenceIdOutOfRange {
                    actual: u64::MAX,
                    maximum: MAX_NETWORK_REFERENCE_ID,
                }
            )
        ));

        let mut excess = attachment.bytes().to_vec();
        excess[8..12].copy_from_slice(
            &u32::try_from(MAX_NETWORK_REFERENCES_PER_ENTITY + 1)
                .unwrap()
                .to_le_bytes(),
        );
        assert!(matches!(
            decode_network_reference_attachment(&excess, &reference_schema),
            Err(ScriptReferenceCompositionError::NetworkReferenceLimit { .. })
        ));
    }
}
