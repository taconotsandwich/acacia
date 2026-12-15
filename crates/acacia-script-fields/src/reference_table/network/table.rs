use std::collections::{BTreeMap, VecDeque};

use super::super::mutation::{AdoptedReference, DetachedReferenceNode};
use super::super::table_tail::ReferenceTableError;
use super::super::table_types::{ReferenceTableTransaction, ScriptReferenceTable};
use super::super::types::{ReferenceId, ReferencePayload};
use super::errors::DetachedReferenceGraphError;
use super::graph::DetachedReferenceGraph;
use super::graph::DetachedReferenceGraphLimits;
use super::graph::DetachedReferenceGraphNode;
use super::graph::DetachedReferenceId;
use super::wire::enforce_limit;
use crate::field_map::SerializedTypeOwnerKind;

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct PreparedDetachedReferenceGraph {
    roots: Vec<ReferenceId>,
    adopted: Vec<AdoptedReference>,
}

impl PreparedDetachedReferenceGraph {
    pub fn roots(&self) -> &[ReferenceId] {
        &self.roots
    }

    pub fn adopted(&self) -> &[AdoptedReference] {
        &self.adopted
    }
}

impl ScriptReferenceTable {
    pub fn detach_reference_graph(
        &self,
        roots: &[ReferenceId],
        limits: DetachedReferenceGraphLimits,
    ) -> Result<DetachedReferenceGraph, DetachedReferenceGraphError> {
        self.detach_reference_graph_with_sources(roots, limits)
            .map(|(graph, _)| graph)
    }

    pub fn detach_reference_graph_with_sources(
        &self,
        roots: &[ReferenceId],
        limits: DetachedReferenceGraphLimits,
    ) -> Result<(DetachedReferenceGraph, Vec<ReferenceId>), DetachedReferenceGraphError> {
        enforce_limit("detached reference roots", limits.max_roots as usize, roots.len())?;
        self.validate_graph()?;
        let mut mappings = BTreeMap::<ReferenceId, DetachedReferenceId>::new();
        let mut pending = VecDeque::new();
        let mut detached_roots = Vec::with_capacity(roots.len());
        for root in roots {
            detached_roots.push(assign_detached_id(*root, self, &mut mappings, &mut pending, limits)?);
        }

        let mut nodes = Vec::new();
        let mut source_ids = Vec::new();
        let mut payload_bytes = 0usize;
        while let Some(source_id) = pending.pop_front() {
            let entry = self
                .get(source_id)
                .ok_or(ReferenceTableError::MissingReference(source_id))?;
            let mut roles = self.schema().owner_payload_reference_roles(
                SerializedTypeOwnerKind::Reference,
                entry.concrete_type_id(),
                entry.payload(),
            )?;
            roles.sort_by(|left, right| {
                left.slot()
                    .cmp(right.slot())
                    .then_with(|| left.byte_offset().cmp(&right.byte_offset()))
            });
            for role in roles {
                assign_detached_id(role.target(), self, &mut mappings, &mut pending, limits)?;
            }
            let payload = self.schema().remap_owner_payload_references(
                SerializedTypeOwnerKind::Reference,
                entry.concrete_type_id(),
                entry.payload(),
                |target| {
                    if target.is_null() {
                        return Ok(ReferenceId::NULL);
                    }
                    let detached = mappings.get(&target).copied().ok_or_else(|| {
                        ReferenceTableError::InvalidSchema(
                            "detached graph traversal missed a reference edge".to_owned(),
                        )
                    })?;
                    ReferenceId::new(u64::from(detached.value()))
                },
            )?;
            payload_bytes = checked_payload_bytes(payload_bytes, &payload)?;
            enforce_limit(
                "detached reference payload bytes",
                limits.max_payload_bytes,
                payload_bytes,
            )?;
            nodes.push(DetachedReferenceGraphNode {
                concrete_type_id: entry.concrete_type_id(),
                layout_id: entry.layout_id().value(),
                payload,
            });
            source_ids.push(source_id);
        }
        let graph = DetachedReferenceGraph {
            roots: detached_roots,
            nodes,
        };
        graph.validate(self.schema(), limits)?;
        debug_assert_eq!(graph.nodes.len(), source_ids.len());
        Ok((graph, source_ids))
    }
}

impl ReferenceTableTransaction<'_> {
    pub fn prepare_detached_reference_graph(
        &mut self,
        graph: &DetachedReferenceGraph,
        limits: DetachedReferenceGraphLimits,
    ) -> Result<PreparedDetachedReferenceGraph, DetachedReferenceGraphError> {
        graph.validate(self.working.schema(), limits)?;
        let snapshot = self.working.snapshot();
        let result = self.prepare_detached_reference_graph_inner(graph);
        if result.is_err() {
            self.working = snapshot;
        }
        result
    }

    fn prepare_detached_reference_graph_inner(
        &mut self,
        graph: &DetachedReferenceGraph,
    ) -> Result<PreparedDetachedReferenceGraph, DetachedReferenceGraphError> {
        let adopted = if graph.nodes.is_empty() {
            Vec::new()
        } else {
            let nodes = graph
                .nodes
                .iter()
                .map(|node| DetachedReferenceNode::new(node.concrete_type_id, node.payload.clone()))
                .collect::<Vec<_>>();
            self.adopt_graph(&nodes, None)?
        };
        if adopted.len() != graph.nodes.len() {
            return Err(DetachedReferenceGraphError::MalformedWire(
                "reference adoption changed the detached node count",
            ));
        }
        let roots = graph
            .roots
            .iter()
            .map(|root| {
                if root.is_null() {
                    return Ok(ReferenceId::NULL);
                }
                adopted.get(root.value() as usize - 1).map(AdoptedReference::id).ok_or(
                    DetachedReferenceGraphError::RootOutOfRange {
                        root_index: 0,
                        local_id: root.value(),
                        node_count: adopted.len(),
                    },
                )
            })
            .collect::<Result<Vec<_>, _>>()?;
        Ok(PreparedDetachedReferenceGraph { roots, adopted })
    }
}

fn assign_detached_id(
    id: ReferenceId,
    table: &ScriptReferenceTable,
    mappings: &mut BTreeMap<ReferenceId, DetachedReferenceId>,
    pending: &mut VecDeque<ReferenceId>,
    limits: DetachedReferenceGraphLimits,
) -> Result<DetachedReferenceId, DetachedReferenceGraphError> {
    if id.is_null() {
        return Ok(DetachedReferenceId::NULL);
    }
    if table.get(id).is_none() {
        return Err(ReferenceTableError::MissingReference(id).into());
    }
    if let Some(detached) = mappings.get(&id) {
        return Ok(*detached);
    }
    let next = mappings
        .len()
        .checked_add(1)
        .ok_or(DetachedReferenceGraphError::WireLengthOverflow)?;
    enforce_limit("detached reference nodes", limits.max_nodes as usize, next)?;
    let detached = DetachedReferenceId::from_ordinal(next)?;
    mappings.insert(id, detached);
    pending.push_back(id);
    Ok(detached)
}

pub(super) fn discover_canonical(
    id: DetachedReferenceId,
    discovered: &mut [bool],
    next_expected: &mut usize,
) -> Result<(), DetachedReferenceGraphError> {
    if id.is_null() {
        return Ok(());
    }
    let index = id.value() as usize - 1;
    if discovered[index] {
        return Ok(());
    }
    let actual = index + 1;
    if actual != *next_expected {
        return Err(DetachedReferenceGraphError::NonCanonicalNodeOrder {
            expected: *next_expected,
            actual,
        });
    }
    discovered[index] = true;
    *next_expected = next_expected
        .checked_add(1)
        .ok_or(DetachedReferenceGraphError::WireLengthOverflow)?;
    Ok(())
}

pub(super) fn validate_root_range(
    root: DetachedReferenceId,
    root_index: usize,
    node_count: usize,
) -> Result<(), DetachedReferenceGraphError> {
    if root.is_null() || root.value() as usize <= node_count {
        return Ok(());
    }
    Err(DetachedReferenceGraphError::RootOutOfRange {
        root_index,
        local_id: root.value(),
        node_count,
    })
}

pub(super) fn checked_payload_bytes(
    current: usize,
    payload: &ReferencePayload,
) -> Result<usize, DetachedReferenceGraphError> {
    payload.dynamic().iter().try_fold(
        current
            .checked_add(payload.fixed().len())
            .ok_or(DetachedReferenceGraphError::WireLengthOverflow)?,
        |total, (name, value)| {
            total
                .checked_add(name.len())
                .and_then(|total| total.checked_add(value.len()))
                .ok_or(DetachedReferenceGraphError::WireLengthOverflow)
        },
    )
}
