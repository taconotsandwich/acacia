use super::*;

pub(super) fn encode_network_reference_attachment(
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

pub(super) fn decode_network_reference_attachment(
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

pub(super) fn prepare_network_reference_graph(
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
