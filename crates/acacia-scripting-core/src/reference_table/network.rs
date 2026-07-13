use std::collections::{BTreeMap, VecDeque};
use std::mem::size_of;

use thiserror::Error;

use super::{
    canonicalize_remapped_set, detached_dynamic_rid_offsets, fixed_field_wire_size, remap_rid_at,
    validate_dynamic_field_payload, AdoptedReference, DetachedReferenceNode, ReferenceEdgeSlot,
    ReferenceId, ReferencePayload, ReferenceSchema, ReferenceTableError, ReferenceTableTransaction,
    ScriptReferenceTable,
};
use crate::field_map::SerializedTypeOwnerKind;

const DETACHED_GRAPH_MAGIC: [u8; 4] = *b"ACRG";
const DETACHED_GRAPH_VERSION: u16 = 1;
const DETACHED_GRAPH_MINIMUM_NODE_BYTES: usize = 24;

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
        let layout = self.owner_layout(owner_kind, owner_type_id).ok_or(
            ReferenceTableError::UnknownSerializedType {
                owner_kind,
                owner_type_id,
            },
        )?;
        let canonical_owner_type_id = layout.type_id;
        match storage {
            ReferenceFieldStorage::Fixed => {
                let Some(field) = layout.fields.iter().find(|field| field.name == field_name)
                else {
                    if layout
                        .dynamic_fields
                        .iter()
                        .any(|field| field.name == field_name)
                    {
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
                let Some(field) = layout
                    .dynamic_fields
                    .iter()
                    .find(|field| field.name == field_name)
                else {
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
                let offsets = detached_dynamic_rid_offsets(
                    owner_kind,
                    canonical_owner_type_id,
                    field,
                    &remapped,
                )?;
                for offset in offsets {
                    remap_rid_at(&mut remapped, offset, &mut |raw| {
                        remap(ReferenceId::new(raw)?)
                    })?;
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

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DetachedReferenceGraphLimits {
    max_roots: u32,
    max_nodes: u32,
    max_payload_bytes: usize,
    max_wire_bytes: usize,
}

impl DetachedReferenceGraphLimits {
    pub const fn new(
        max_roots: u32,
        max_nodes: u32,
        max_payload_bytes: usize,
        max_wire_bytes: usize,
    ) -> Self {
        Self {
            max_roots,
            max_nodes,
            max_payload_bytes,
            max_wire_bytes,
        }
    }

    pub const fn max_roots(self) -> u32 {
        self.max_roots
    }

    pub const fn max_nodes(self) -> u32 {
        self.max_nodes
    }

    pub const fn max_payload_bytes(self) -> usize {
        self.max_payload_bytes
    }

    pub const fn max_wire_bytes(self) -> usize {
        self.max_wire_bytes
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, Ord, PartialEq, PartialOrd)]
pub struct DetachedReferenceId(u32);

impl DetachedReferenceId {
    pub const NULL: Self = Self(0);

    pub const fn get(self) -> u32 {
        self.0
    }

    pub const fn is_null(self) -> bool {
        self.0 == 0
    }

    fn from_ordinal(ordinal: usize) -> Result<Self, DetachedReferenceGraphError> {
        let value =
            u32::try_from(ordinal).map_err(|_| DetachedReferenceGraphError::LengthOutOfRange {
                resource: "detached reference ordinal",
                actual: ordinal,
            })?;
        Ok(Self(value))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DetachedReferenceGraphNode {
    concrete_type_id: u64,
    layout_id: u64,
    payload: ReferencePayload,
}

impl DetachedReferenceGraphNode {
    pub const fn concrete_type_id(&self) -> u64 {
        self.concrete_type_id
    }

    pub const fn layout_id(&self) -> u64 {
        self.layout_id
    }

    pub fn payload(&self) -> &ReferencePayload {
        &self.payload
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DetachedReferenceGraph {
    roots: Vec<DetachedReferenceId>,
    nodes: Vec<DetachedReferenceGraphNode>,
}

impl DetachedReferenceGraph {
    pub fn roots(&self) -> &[DetachedReferenceId] {
        &self.roots
    }

    pub fn nodes(&self) -> &[DetachedReferenceGraphNode] {
        &self.nodes
    }

    pub fn encode(
        &self,
        schema: &ReferenceSchema,
        limits: DetachedReferenceGraphLimits,
    ) -> Result<Vec<u8>, DetachedReferenceGraphError> {
        self.validate(schema, limits)?;
        let root_count = u32::try_from(self.roots.len()).map_err(|_| {
            DetachedReferenceGraphError::LengthOutOfRange {
                resource: "detached reference roots",
                actual: self.roots.len(),
            }
        })?;
        let node_count = u32::try_from(self.nodes.len()).map_err(|_| {
            DetachedReferenceGraphError::LengthOutOfRange {
                resource: "detached reference nodes",
                actual: self.nodes.len(),
            }
        })?;
        let mut encoded = Vec::new();
        push_bytes(&mut encoded, &DETACHED_GRAPH_MAGIC, limits)?;
        push_u16(&mut encoded, DETACHED_GRAPH_VERSION, limits)?;
        push_u16(&mut encoded, 0, limits)?;
        push_u32(&mut encoded, root_count, limits)?;
        push_u32(&mut encoded, node_count, limits)?;
        for root in &self.roots {
            push_u32(&mut encoded, root.get(), limits)?;
        }
        for node in &self.nodes {
            push_u64(&mut encoded, node.concrete_type_id, limits)?;
            push_u64(&mut encoded, node.layout_id, limits)?;
            encode_payload(&mut encoded, &node.payload, limits)?;
        }
        Ok(encoded)
    }

    pub fn decode(
        bytes: &[u8],
        schema: &ReferenceSchema,
        limits: DetachedReferenceGraphLimits,
    ) -> Result<Self, DetachedReferenceGraphError> {
        enforce_limit(
            "detached graph wire bytes",
            limits.max_wire_bytes,
            bytes.len(),
        )?;
        let mut cursor = WireCursor::new(bytes);
        if cursor.read_exact(4)? != DETACHED_GRAPH_MAGIC {
            return Err(DetachedReferenceGraphError::InvalidMagic);
        }
        let version = cursor.read_u16()?;
        if version != DETACHED_GRAPH_VERSION {
            return Err(DetachedReferenceGraphError::UnsupportedVersion(version));
        }
        let flags = cursor.read_u16()?;
        if flags != 0 {
            return Err(DetachedReferenceGraphError::UnsupportedFlags(flags));
        }
        let root_count = cursor.read_u32()?;
        let node_count = cursor.read_u32()?;
        enforce_limit(
            "detached reference roots",
            limits.max_roots as usize,
            root_count as usize,
        )?;
        enforce_limit(
            "detached reference nodes",
            limits.max_nodes as usize,
            node_count as usize,
        )?;
        let minimum_body_bytes = usize::try_from(root_count)
            .ok()
            .and_then(|roots| roots.checked_mul(size_of::<u32>()))
            .and_then(|roots| {
                usize::try_from(node_count)
                    .ok()
                    .and_then(|nodes| nodes.checked_mul(DETACHED_GRAPH_MINIMUM_NODE_BYTES))
                    .and_then(|nodes| roots.checked_add(nodes))
            })
            .ok_or(DetachedReferenceGraphError::WireLengthOverflow)?;
        if minimum_body_bytes > cursor.remaining() {
            return Err(DetachedReferenceGraphError::MalformedWire(
                "declared graph counts exceed the packet body",
            ));
        }

        let mut roots = Vec::with_capacity(root_count as usize);
        for _ in 0..root_count {
            roots.push(DetachedReferenceId(cursor.read_u32()?));
        }
        let mut payload_bytes = 0usize;
        let mut nodes = Vec::with_capacity(node_count as usize);
        for _ in 0..node_count {
            let concrete_type_id = cursor.read_u64()?;
            let layout_id = cursor.read_u64()?;
            let payload = decode_payload(&mut cursor, &mut payload_bytes, limits)?;
            nodes.push(DetachedReferenceGraphNode {
                concrete_type_id,
                layout_id,
                payload,
            });
        }
        if cursor.remaining() != 0 {
            return Err(DetachedReferenceGraphError::TrailingBytes(
                cursor.remaining(),
            ));
        }
        let graph = Self { roots, nodes };
        graph.validate(schema, limits)?;
        Ok(graph)
    }

    fn validate(
        &self,
        schema: &ReferenceSchema,
        limits: DetachedReferenceGraphLimits,
    ) -> Result<(), DetachedReferenceGraphError> {
        enforce_limit(
            "detached reference roots",
            limits.max_roots as usize,
            self.roots.len(),
        )?;
        enforce_limit(
            "detached reference nodes",
            limits.max_nodes as usize,
            self.nodes.len(),
        )?;
        let mut payload_bytes = 0usize;
        let mut edges = Vec::with_capacity(self.nodes.len());
        for (index, node) in self.nodes.iter().enumerate() {
            payload_bytes = checked_payload_bytes(payload_bytes, &node.payload)?;
            enforce_limit(
                "detached reference payload bytes",
                limits.max_payload_bytes,
                payload_bytes,
            )?;
            let expected_layout_id = schema
                .reference_layout_id(node.concrete_type_id)
                .ok_or(ReferenceTableError::UnknownConcreteType(
                    node.concrete_type_id,
                ))?
                .get();
            if node.layout_id != expected_layout_id {
                return Err(DetachedReferenceGraphError::LayoutMismatch {
                    local_id: index + 1,
                    concrete_type_id: node.concrete_type_id,
                    expected: expected_layout_id,
                    actual: node.layout_id,
                });
            }
            let mut roles = schema.owner_payload_reference_roles(
                SerializedTypeOwnerKind::Reference,
                node.concrete_type_id,
                &node.payload,
            )?;
            roles.sort_by(|left, right| {
                left.slot()
                    .cmp(right.slot())
                    .then_with(|| left.byte_offset().cmp(&right.byte_offset()))
            });
            let mut node_edges = Vec::with_capacity(roles.len());
            for role in roles {
                let target = role.target().get();
                if target == 0 {
                    continue;
                }
                let target_index = usize::try_from(target - 1)
                    .ok()
                    .filter(|target_index| *target_index < self.nodes.len())
                    .ok_or_else(|| DetachedReferenceGraphError::NodeReferenceOutOfRange {
                        source_local_id: index + 1,
                        slot: Box::new(role.slot().clone()),
                        local_id: target,
                        node_count: self.nodes.len(),
                    })?;
                let target_node = &self.nodes[target_index];
                if !role.contract().accepts(target_node.concrete_type_id) {
                    return Err(DetachedReferenceGraphError::ContractMismatch {
                        source_local_id: index + 1,
                        slot: Box::new(role.slot().clone()),
                        target_local_id: target_index + 1,
                        declared_type: role.contract().declared_type().to_owned().into_boxed_str(),
                        actual_type: schema
                            .reference_type_name(target_node.concrete_type_id)
                            .map(str::to_owned)
                            .unwrap_or_else(|| format!("{:#018x}", target_node.concrete_type_id))
                            .into_boxed_str(),
                    });
                }
                node_edges.push(DetachedReferenceId::from_ordinal(target_index + 1)?);
            }
            edges.push(node_edges);
        }

        let mut next_expected = 1usize;
        let mut discovered = vec![false; self.nodes.len()];
        for (root_index, root) in self.roots.iter().copied().enumerate() {
            validate_root_range(root, root_index, self.nodes.len())?;
            discover_canonical(root, &mut discovered, &mut next_expected)?;
        }
        for (index, node_edges) in edges.iter().enumerate() {
            if !discovered[index] {
                return Err(DetachedReferenceGraphError::UnreachableNode {
                    local_id: index + 1,
                });
            }
            for target in node_edges {
                discover_canonical(*target, &mut discovered, &mut next_expected)?;
            }
        }
        Ok(())
    }
}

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
        enforce_limit(
            "detached reference roots",
            limits.max_roots as usize,
            roots.len(),
        )?;
        self.validate_graph()?;
        let mut mappings = BTreeMap::<ReferenceId, DetachedReferenceId>::new();
        let mut pending = VecDeque::new();
        let mut detached_roots = Vec::with_capacity(roots.len());
        for root in roots {
            detached_roots.push(assign_detached_id(
                *root,
                self,
                &mut mappings,
                &mut pending,
                limits,
            )?);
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
                    ReferenceId::new(u64::from(detached.get()))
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
                layout_id: entry.layout_id().get(),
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
                adopted
                    .get(root.get() as usize - 1)
                    .map(AdoptedReference::id)
                    .ok_or(DetachedReferenceGraphError::RootOutOfRange {
                        root_index: 0,
                        local_id: root.get(),
                        node_count: adopted.len(),
                    })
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

fn discover_canonical(
    id: DetachedReferenceId,
    discovered: &mut [bool],
    next_expected: &mut usize,
) -> Result<(), DetachedReferenceGraphError> {
    if id.is_null() {
        return Ok(());
    }
    let index = id.get() as usize - 1;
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

fn validate_root_range(
    root: DetachedReferenceId,
    root_index: usize,
    node_count: usize,
) -> Result<(), DetachedReferenceGraphError> {
    if root.is_null() || root.get() as usize <= node_count {
        return Ok(());
    }
    Err(DetachedReferenceGraphError::RootOutOfRange {
        root_index,
        local_id: root.get(),
        node_count,
    })
}

fn checked_payload_bytes(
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

fn encode_payload(
    output: &mut Vec<u8>,
    payload: &ReferencePayload,
    limits: DetachedReferenceGraphLimits,
) -> Result<(), DetachedReferenceGraphError> {
    let fixed_length = u32::try_from(payload.fixed().len()).map_err(|_| {
        DetachedReferenceGraphError::LengthOutOfRange {
            resource: "reference fixed payload",
            actual: payload.fixed().len(),
        }
    })?;
    let dynamic_count = u32::try_from(payload.dynamic().len()).map_err(|_| {
        DetachedReferenceGraphError::LengthOutOfRange {
            resource: "reference dynamic field count",
            actual: payload.dynamic().len(),
        }
    })?;
    push_u32(output, fixed_length, limits)?;
    push_bytes(output, payload.fixed(), limits)?;
    push_u32(output, dynamic_count, limits)?;
    for (name, value) in payload.dynamic() {
        let name_length = u32::try_from(name.len()).map_err(|_| {
            DetachedReferenceGraphError::LengthOutOfRange {
                resource: "reference dynamic field name",
                actual: name.len(),
            }
        })?;
        let value_length = u32::try_from(value.len()).map_err(|_| {
            DetachedReferenceGraphError::LengthOutOfRange {
                resource: "reference dynamic field payload",
                actual: value.len(),
            }
        })?;
        push_u32(output, name_length, limits)?;
        push_bytes(output, name.as_bytes(), limits)?;
        push_u32(output, value_length, limits)?;
        push_bytes(output, value, limits)?;
    }
    Ok(())
}

fn decode_payload(
    cursor: &mut WireCursor<'_>,
    payload_bytes: &mut usize,
    limits: DetachedReferenceGraphLimits,
) -> Result<ReferencePayload, DetachedReferenceGraphError> {
    let fixed_length = cursor.read_u32()? as usize;
    *payload_bytes = payload_bytes
        .checked_add(fixed_length)
        .ok_or(DetachedReferenceGraphError::WireLengthOverflow)?;
    enforce_limit(
        "detached reference payload bytes",
        limits.max_payload_bytes,
        *payload_bytes,
    )?;
    let fixed = cursor.read_exact(fixed_length)?.to_vec();
    let dynamic_count = cursor.read_u32()? as usize;
    let minimum_dynamic_headers = dynamic_count
        .checked_mul(size_of::<u32>() * 2)
        .ok_or(DetachedReferenceGraphError::WireLengthOverflow)?;
    if minimum_dynamic_headers > cursor.remaining() {
        return Err(DetachedReferenceGraphError::MalformedWire(
            "declared dynamic field count exceeds the packet body",
        ));
    }
    let mut dynamic = BTreeMap::new();
    let mut previous_name: Option<String> = None;
    for _ in 0..dynamic_count {
        let name_length = cursor.read_u32()? as usize;
        *payload_bytes = payload_bytes
            .checked_add(name_length)
            .ok_or(DetachedReferenceGraphError::WireLengthOverflow)?;
        enforce_limit(
            "detached reference payload bytes",
            limits.max_payload_bytes,
            *payload_bytes,
        )?;
        let name = std::str::from_utf8(cursor.read_exact(name_length)?)
            .map_err(|_| DetachedReferenceGraphError::InvalidFieldNameUtf8)?
            .to_owned();
        if previous_name
            .as_ref()
            .is_some_and(|previous| previous >= &name)
        {
            return Err(DetachedReferenceGraphError::NonCanonicalFieldOrder {
                previous: previous_name.unwrap_or_default(),
                next: name,
            });
        }
        let value_length = cursor.read_u32()? as usize;
        *payload_bytes = payload_bytes
            .checked_add(value_length)
            .ok_or(DetachedReferenceGraphError::WireLengthOverflow)?;
        enforce_limit(
            "detached reference payload bytes",
            limits.max_payload_bytes,
            *payload_bytes,
        )?;
        let value = cursor.read_exact(value_length)?.to_vec();
        previous_name = Some(name.clone());
        dynamic.insert(name, value);
    }
    Ok(ReferencePayload::new(fixed, dynamic))
}

fn push_u16(
    output: &mut Vec<u8>,
    value: u16,
    limits: DetachedReferenceGraphLimits,
) -> Result<(), DetachedReferenceGraphError> {
    push_bytes(output, &value.to_le_bytes(), limits)
}

fn push_u32(
    output: &mut Vec<u8>,
    value: u32,
    limits: DetachedReferenceGraphLimits,
) -> Result<(), DetachedReferenceGraphError> {
    push_bytes(output, &value.to_le_bytes(), limits)
}

fn push_u64(
    output: &mut Vec<u8>,
    value: u64,
    limits: DetachedReferenceGraphLimits,
) -> Result<(), DetachedReferenceGraphError> {
    push_bytes(output, &value.to_le_bytes(), limits)
}

fn push_bytes(
    output: &mut Vec<u8>,
    bytes: &[u8],
    limits: DetachedReferenceGraphLimits,
) -> Result<(), DetachedReferenceGraphError> {
    let next_length = output
        .len()
        .checked_add(bytes.len())
        .ok_or(DetachedReferenceGraphError::WireLengthOverflow)?;
    enforce_limit(
        "detached graph wire bytes",
        limits.max_wire_bytes,
        next_length,
    )?;
    output.extend_from_slice(bytes);
    Ok(())
}

fn enforce_limit(
    resource: &'static str,
    limit: usize,
    actual: usize,
) -> Result<(), DetachedReferenceGraphError> {
    if actual <= limit {
        return Ok(());
    }
    Err(DetachedReferenceGraphError::LimitExceeded {
        resource,
        limit,
        actual,
    })
}

struct WireCursor<'a> {
    bytes: &'a [u8],
    position: usize,
}

impl<'a> WireCursor<'a> {
    const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, position: 0 }
    }

    fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.position)
    }

    fn read_exact(&mut self, length: usize) -> Result<&'a [u8], DetachedReferenceGraphError> {
        let end = self
            .position
            .checked_add(length)
            .ok_or(DetachedReferenceGraphError::WireLengthOverflow)?;
        let bytes = self
            .bytes
            .get(self.position..end)
            .ok_or(DetachedReferenceGraphError::UnexpectedEndOfWire)?;
        self.position = end;
        Ok(bytes)
    }

    fn read_u16(&mut self) -> Result<u16, DetachedReferenceGraphError> {
        let bytes = self.read_exact(size_of::<u16>())?;
        Ok(u16::from_le_bytes(bytes.try_into().map_err(|_| {
            DetachedReferenceGraphError::UnexpectedEndOfWire
        })?))
    }

    fn read_u32(&mut self) -> Result<u32, DetachedReferenceGraphError> {
        let bytes = self.read_exact(size_of::<u32>())?;
        Ok(u32::from_le_bytes(bytes.try_into().map_err(|_| {
            DetachedReferenceGraphError::UnexpectedEndOfWire
        })?))
    }

    fn read_u64(&mut self) -> Result<u64, DetachedReferenceGraphError> {
        let bytes = self.read_exact(size_of::<u64>())?;
        Ok(u64::from_le_bytes(bytes.try_into().map_err(|_| {
            DetachedReferenceGraphError::UnexpectedEndOfWire
        })?))
    }
}

#[derive(Clone, Debug, Error, Eq, PartialEq)]
pub enum ReferenceFieldRemapError {
    #[error(transparent)]
    ReferenceTable(#[from] ReferenceTableError),
    #[error("unknown {owner_kind:?} type {owner_type_id:#018x} field {field_name:?}")]
    UnknownField {
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        field_name: String,
    },
    #[error(
        "{owner_kind:?} type {owner_type_id:#018x} field {field_name:?} uses {expected:?} storage, not {actual:?}"
    )]
    StorageMismatch {
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        field_name: String,
        expected: ReferenceFieldStorage,
        actual: ReferenceFieldStorage,
    },
    #[error(
        "{owner_kind:?} type {owner_type_id:#018x} {storage:?} field {field_name:?} has no RID slots"
    )]
    NoReferenceSlots {
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        field_name: String,
        storage: ReferenceFieldStorage,
    },
    #[error(
        "{owner_kind:?} type {owner_type_id:#018x} fixed field {field_name:?} requires {expected} bytes, got {actual}"
    )]
    PayloadSize {
        owner_kind: SerializedTypeOwnerKind,
        owner_type_id: u64,
        field_name: String,
        expected: usize,
        actual: usize,
    },
}

#[derive(Clone, Debug, Error, Eq, PartialEq)]
pub enum DetachedReferenceGraphError {
    #[error(transparent)]
    ReferenceTable(#[from] ReferenceTableError),
    #[error("{resource} uses {actual}, exceeding the limit {limit}")]
    LimitExceeded {
        resource: &'static str,
        limit: usize,
        actual: usize,
    },
    #[error("{resource} length {actual} exceeds the detached graph wire range")]
    LengthOutOfRange {
        resource: &'static str,
        actual: usize,
    },
    #[error("detached reference graph wire length overflowed")]
    WireLengthOverflow,
    #[error("detached reference graph has invalid magic")]
    InvalidMagic,
    #[error("detached reference graph version {0} is unsupported")]
    UnsupportedVersion(u16),
    #[error("detached reference graph flags {0:#06x} are unsupported")]
    UnsupportedFlags(u16),
    #[error("detached reference graph ended before its declared payload")]
    UnexpectedEndOfWire,
    #[error("malformed detached reference graph: {0}")]
    MalformedWire(&'static str),
    #[error("detached reference graph contains {0} trailing bytes")]
    TrailingBytes(usize),
    #[error("detached reference dynamic field name is not valid UTF-8")]
    InvalidFieldNameUtf8,
    #[error(
        "detached reference dynamic fields are not in canonical order: {previous:?} precedes {next:?}"
    )]
    NonCanonicalFieldOrder { previous: String, next: String },
    #[error(
        "detached reference root {root_index} targets local ID {local_id}, outside graph range 1..={node_count}"
    )]
    RootOutOfRange {
        root_index: usize,
        local_id: u32,
        node_count: usize,
    },
    #[error(
        "detached reference node {source_local_id} edge {slot:?} targets local ID {local_id}, outside graph range 1..={node_count}"
    )]
    NodeReferenceOutOfRange {
        source_local_id: usize,
        slot: Box<ReferenceEdgeSlot>,
        local_id: u64,
        node_count: usize,
    },
    #[error(
        "detached reference node order is not canonical: expected local ID {expected}, encountered {actual}"
    )]
    NonCanonicalNodeOrder { expected: usize, actual: usize },
    #[error("detached reference node {local_id} is unreachable from the selected roots")]
    UnreachableNode { local_id: usize },
    #[error(
        "detached reference node {local_id} type {concrete_type_id:#018x} has layout {actual:#018x}, expected {expected:#018x}"
    )]
    LayoutMismatch {
        local_id: usize,
        concrete_type_id: u64,
        expected: u64,
        actual: u64,
    },
    #[error(
        "detached reference node {source_local_id} edge {slot:?} targets node {target_local_id} of type {actual_type:?}, outside contract {declared_type:?}"
    )]
    ContractMismatch {
        source_local_id: usize,
        slot: Box<ReferenceEdgeSlot>,
        target_local_id: usize,
        declared_type: Box<str>,
        actual_type: Box<str>,
    },
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::field_map::{
        seal_field_map_metadata_layout_fingerprints, DynamicFieldDefault, DynamicFieldEntry,
        DynamicFieldKind, DynamicReferenceRole, FieldBlobEntry, FieldEntry, FieldMapMetadata,
        FieldMapResource, ReferenceBinding, ReferenceContract, ReferenceContractId,
        ReferenceFieldRole, ReferenceImplementer, ReferenceTypeEntry, DYNAMIC_TAG_I32,
        FIELD_TAG_REFERENCE_RID,
    };
    use crate::script_host::GCHandle;

    const TYPE_A: u64 = 0xa1;
    const TYPE_B: u64 = 0xb2;

    fn limits() -> DetachedReferenceGraphLimits {
        DetachedReferenceGraphLimits::new(16, 16, 4 * 1024, 8 * 1024)
    }

    fn field_blob(
        type_id: u64,
        blob_size: u32,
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
            blob_alignment: if blob_size == 0 { 1 } else { 8 },
            fields,
            dynamic_fields,
            default_blob: vec![0; blob_size as usize],
            dynamic_defaults,
        }
    }

    fn schema() -> Arc<ReferenceSchema> {
        let type_a = ReferenceTypeEntry {
            full_name: "Game.ReferenceA".to_owned(),
            factory_eligible: true,
            field_blob: field_blob(
                TYPE_A,
                8,
                vec![FieldEntry {
                    replication: Default::default(),
                    type_tag: FIELD_TAG_REFERENCE_RID,
                    ecs_offset: 0,
                    name: "Next".to_owned(),
                    aliases: Vec::new(),
                }],
                vec![DynamicFieldEntry {
                    replication: Default::default(),
                    kind: DynamicFieldKind::Set,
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
            ),
        };
        let type_b = ReferenceTypeEntry {
            full_name: "Game.ReferenceB".to_owned(),
            factory_eligible: true,
            field_blob: field_blob(
                TYPE_B,
                4,
                vec![FieldEntry {
                    replication: Default::default(),
                    type_tag: DYNAMIC_TAG_I32,
                    ecs_offset: 0,
                    name: "Value".to_owned(),
                    aliases: Vec::new(),
                }],
                Vec::new(),
                Vec::new(),
            ),
        };
        let metadata = seal_field_map_metadata_layout_fingerprints(FieldMapMetadata {
            script_types: Vec::new(),
            reference_types: vec![type_a, type_b],
            reference_contracts: vec![ReferenceContract {
                declared_type: "Game.ReferenceA".to_owned(),
                implementers: vec![
                    ReferenceImplementer {
                        full_name: "Game.ReferenceA".to_owned(),
                        type_id: TYPE_A,
                    },
                    ReferenceImplementer {
                        full_name: "Game.ReferenceB".to_owned(),
                        type_id: TYPE_B,
                    },
                ],
            }],
            reference_bindings: vec![
                ReferenceBinding {
                    owner_kind: SerializedTypeOwnerKind::Reference,
                    owner_type_id: TYPE_A,
                    field_name: "Next".to_owned(),
                    role: ReferenceFieldRole::Fixed,
                    contract_id: ReferenceContractId(0),
                },
                ReferenceBinding {
                    owner_kind: SerializedTypeOwnerKind::Reference,
                    owner_type_id: TYPE_A,
                    field_name: "Links".to_owned(),
                    role: ReferenceFieldRole::Dynamic {
                        role: DynamicReferenceRole::Element,
                        aggregate_path: None,
                    },
                    contract_id: ReferenceContractId(0),
                },
            ],
        })
        .unwrap();
        FieldMapResource::from_metadata(metadata).reference_schema()
    }

    fn read_fixed_rid(table: &ReferenceTableTransaction<'_>, id: ReferenceId) -> ReferenceId {
        let bytes: [u8; 8] = table.get(id).unwrap().fixed().try_into().unwrap();
        ReferenceId::new(u64::from_le_bytes(bytes)).unwrap()
    }

    fn source_cycle() -> (ScriptReferenceTable, ReferenceId, ReferenceId) {
        let mut table = ScriptReferenceTable::new(schema());
        table.create(TYPE_A).unwrap();
        let mut transaction = table.transaction();
        let first = transaction.create(TYPE_A).unwrap();
        let second = transaction.create(TYPE_A).unwrap();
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

    #[test]
    fn selected_field_helper_remaps_fixed_and_dynamic_rids_without_owner_payload() {
        let schema = schema();
        let fixed = 7u64.to_le_bytes();
        let remapped = schema
            .remap_reference_field_payload(
                SerializedTypeOwnerKind::Reference,
                TYPE_A,
                "Next",
                ReferenceFieldStorage::Fixed,
                &fixed,
                |id| {
                    assert_eq!(id.get(), 7);
                    ReferenceId::new(2)
                },
            )
            .unwrap();
        assert_eq!(remapped, 2u64.to_le_bytes());

        let mut set = Vec::new();
        set.extend_from_slice(&2i32.to_le_bytes());
        set.extend_from_slice(&1u64.to_le_bytes());
        set.extend_from_slice(&3u64.to_le_bytes());
        let remapped = schema
            .remap_reference_field_payload(
                SerializedTypeOwnerKind::Reference,
                TYPE_A,
                "Links",
                ReferenceFieldStorage::Dynamic,
                &set,
                |_| ReferenceId::new(2),
            )
            .unwrap();
        assert_eq!(&remapped[..4], &1i32.to_le_bytes());
        assert_eq!(&remapped[4..], &2u64.to_le_bytes());
    }

    #[test]
    fn selected_field_helper_rejects_wrong_storage_size_and_non_rid_fields() {
        let schema = schema();
        assert!(matches!(
            schema.remap_reference_field_payload(
                SerializedTypeOwnerKind::Reference,
                TYPE_A,
                "Links",
                ReferenceFieldStorage::Fixed,
                &[],
                Ok,
            ),
            Err(ReferenceFieldRemapError::StorageMismatch {
                expected: ReferenceFieldStorage::Dynamic,
                actual: ReferenceFieldStorage::Fixed,
                ..
            })
        ));
        assert!(matches!(
            schema.remap_reference_field_payload(
                SerializedTypeOwnerKind::Reference,
                TYPE_A,
                "Next",
                ReferenceFieldStorage::Fixed,
                &[0; 7],
                Ok,
            ),
            Err(ReferenceFieldRemapError::PayloadSize {
                expected: 8,
                actual: 7,
                ..
            })
        ));
        assert!(matches!(
            schema.remap_reference_field_payload(
                SerializedTypeOwnerKind::Reference,
                TYPE_B,
                "Value",
                ReferenceFieldStorage::Fixed,
                &0i32.to_le_bytes(),
                Ok,
            ),
            Err(ReferenceFieldRemapError::NoReferenceSlots { .. })
        ));
    }

    #[test]
    fn detached_graph_round_trip_preserves_alias_cycle_and_allocates_fresh_ids() {
        let (source, first, second) = source_cycle();
        let roots = [first, second, first, ReferenceId::NULL];
        let raw_graph = source.detach_reference_graph(&roots, limits()).unwrap();
        let (graph, source_ids) = source
            .detach_reference_graph_with_sources(&roots, limits())
            .unwrap();
        assert_eq!(graph, raw_graph);
        assert_eq!(source_ids, vec![first, second]);
        assert_eq!(
            graph
                .roots()
                .iter()
                .map(|root| root.get())
                .collect::<Vec<_>>(),
            vec![1, 2, 1, 0]
        );
        assert_eq!(graph.nodes().len(), 2);
        let encoded = graph.encode(source.schema(), limits()).unwrap();
        assert_eq!(encoded, graph.encode(source.schema(), limits()).unwrap());
        let decoded = DetachedReferenceGraph::decode(&encoded, source.schema(), limits()).unwrap();
        assert_eq!(decoded, graph);

        let mut destination = ScriptReferenceTable::new(schema());
        for _ in 0..5 {
            destination.create(TYPE_A).unwrap();
        }
        let mut transaction = destination.transaction();
        let prepared = transaction
            .prepare_detached_reference_graph(&decoded, limits())
            .unwrap();
        assert_eq!(prepared.roots()[0], prepared.roots()[2]);
        assert_eq!(prepared.roots()[3], ReferenceId::NULL);
        assert_ne!(prepared.roots()[0], first);
        assert_ne!(prepared.roots()[1], second);
        assert_eq!(
            read_fixed_rid(&transaction, prepared.roots()[0]),
            prepared.roots()[1]
        );
        assert_eq!(
            read_fixed_rid(&transaction, prepared.roots()[1]),
            prepared.roots()[0]
        );
        for adopted in prepared.adopted() {
            assert_eq!(
                transaction.get(adopted.id()).unwrap().gc_handle(),
                GCHandle(0)
            );
        }
        transaction.commit().unwrap();
        assert_eq!(destination.len(), 7);
    }

    #[test]
    fn graph_exports_only_nodes_reachable_from_selected_roots() {
        let (source, first, _) = source_cycle();
        let graph = source.detach_reference_graph(&[first], limits()).unwrap();
        assert_eq!(graph.nodes().len(), 2);
        assert_eq!(graph.roots(), &[DetachedReferenceId(1)]);
        assert_eq!(source.len(), 3);
    }

    #[test]
    fn strict_codec_rejects_version_flags_ranges_and_trailing_bytes() {
        let (source, first, _) = source_cycle();
        let graph = source.detach_reference_graph(&[first], limits()).unwrap();
        let encoded = graph.encode(source.schema(), limits()).unwrap();

        let mut wrong_version = encoded.clone();
        wrong_version[4..6].copy_from_slice(&2u16.to_le_bytes());
        assert_eq!(
            DetachedReferenceGraph::decode(&wrong_version, source.schema(), limits()),
            Err(DetachedReferenceGraphError::UnsupportedVersion(2))
        );

        let mut flags = encoded.clone();
        flags[6..8].copy_from_slice(&1u16.to_le_bytes());
        assert_eq!(
            DetachedReferenceGraph::decode(&flags, source.schema(), limits()),
            Err(DetachedReferenceGraphError::UnsupportedFlags(1))
        );

        let mut invalid_root = encoded.clone();
        invalid_root[16..20].copy_from_slice(&3u32.to_le_bytes());
        assert!(matches!(
            DetachedReferenceGraph::decode(&invalid_root, source.schema(), limits()),
            Err(DetachedReferenceGraphError::RootOutOfRange {
                root_index: 0,
                local_id: 3,
                node_count: 2
            })
        ));

        let mut trailing = encoded;
        trailing.push(0);
        assert_eq!(
            DetachedReferenceGraph::decode(&trailing, source.schema(), limits()),
            Err(DetachedReferenceGraphError::TrailingBytes(1))
        );
    }

    #[test]
    fn invalid_graph_rejection_does_not_mutate_the_staged_table() {
        let (source, first, _) = source_cycle();
        let mut graph = source.detach_reference_graph(&[first], limits()).unwrap();
        graph.nodes[0].layout_id ^= 1;

        let mut destination = ScriptReferenceTable::new(schema());
        let existing = destination.create(TYPE_A).unwrap();
        let mut transaction = destination.transaction();
        assert!(matches!(
            transaction.prepare_detached_reference_graph(&graph, limits()),
            Err(DetachedReferenceGraphError::LayoutMismatch { local_id: 1, .. })
        ));
        assert!(transaction.get(existing).is_some());
        let next = transaction.create(TYPE_A).unwrap();
        assert_eq!(next.get(), existing.get() + 1);
        transaction.commit().unwrap();
        assert_eq!(destination.len(), 2);
    }

    #[test]
    fn graph_limits_are_enforced_before_export_or_decode_allocation() {
        let (source, first, _) = source_cycle();
        let one_node = DetachedReferenceGraphLimits::new(16, 1, 4 * 1024, 8 * 1024);
        assert!(matches!(
            source.detach_reference_graph(&[first], one_node),
            Err(DetachedReferenceGraphError::LimitExceeded {
                resource: "detached reference nodes",
                limit: 1,
                actual: 2
            })
        ));

        let graph = source.detach_reference_graph(&[first], limits()).unwrap();
        let encoded = graph.encode(source.schema(), limits()).unwrap();
        let tiny_wire = DetachedReferenceGraphLimits::new(16, 16, 4 * 1024, encoded.len() - 1);
        assert!(matches!(
            DetachedReferenceGraph::decode(&encoded, source.schema(), tiny_wire),
            Err(DetachedReferenceGraphError::LimitExceeded {
                resource: "detached graph wire bytes",
                ..
            })
        ));
    }

    #[test]
    fn null_only_graph_round_trips_without_allocating_references() {
        let source = ScriptReferenceTable::new(schema());
        let graph = source
            .detach_reference_graph(&[ReferenceId::NULL], limits())
            .unwrap();
        assert!(graph.nodes().is_empty());
        let encoded = graph.encode(source.schema(), limits()).unwrap();
        let decoded = DetachedReferenceGraph::decode(&encoded, source.schema(), limits()).unwrap();

        let mut destination = ScriptReferenceTable::new(schema());
        let mut transaction = destination.transaction();
        let prepared = transaction
            .prepare_detached_reference_graph(&decoded, limits())
            .unwrap();
        assert_eq!(prepared.roots(), &[ReferenceId::NULL]);
        assert!(prepared.adopted().is_empty());
        transaction.commit().unwrap();
        assert!(destination.is_empty());
    }
}
