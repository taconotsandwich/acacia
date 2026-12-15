use std::mem::size_of;

use super::super::schema_types::ReferenceSchema;
use super::super::table_tail::ReferenceTableError;
use super::super::types::ReferencePayload;
use super::errors::DetachedReferenceGraphError;
use super::field::DETACHED_GRAPH_MAGIC;
use super::field::DETACHED_GRAPH_MINIMUM_NODE_BYTES;
use super::field::DETACHED_GRAPH_VERSION;
use super::table::checked_payload_bytes;
use super::table::discover_canonical;
use super::table::validate_root_range;
use super::wire::WireCursor;
use super::wire::decode_payload;
use super::wire::encode_payload;
use super::wire::enforce_limit;
use super::wire::push_bytes;
use super::wire::push_u16;
use super::wire::push_u32;
use super::wire::push_u64;
use crate::field_map::SerializedTypeOwnerKind;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DetachedReferenceGraphLimits {
    pub(super) max_roots: u32,
    pub(super) max_nodes: u32,
    pub(super) max_payload_bytes: usize,
    pub(super) max_wire_bytes: usize,
}

impl DetachedReferenceGraphLimits {
    pub const fn new(max_roots: u32, max_nodes: u32, max_payload_bytes: usize, max_wire_bytes: usize) -> Self {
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
pub struct DetachedReferenceId(pub(super) u32);

impl DetachedReferenceId {
    pub const NULL: Self = Self(0);

    pub const fn value(self) -> u32 {
        self.0
    }

    pub const fn is_null(self) -> bool {
        self.0 == 0
    }

    pub(super) fn from_ordinal(ordinal: usize) -> Result<Self, DetachedReferenceGraphError> {
        let value = u32::try_from(ordinal).map_err(|_| DetachedReferenceGraphError::LengthOutOfRange {
            resource: "detached reference ordinal",
            actual: ordinal,
        })?;
        Ok(Self(value))
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct DetachedReferenceGraphNode {
    pub(super) concrete_type_id: u64,
    pub(super) layout_id: u64,
    pub(super) payload: ReferencePayload,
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
    pub(super) roots: Vec<DetachedReferenceId>,
    pub(super) nodes: Vec<DetachedReferenceGraphNode>,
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
        let root_count =
            u32::try_from(self.roots.len()).map_err(|_| DetachedReferenceGraphError::LengthOutOfRange {
                resource: "detached reference roots",
                actual: self.roots.len(),
            })?;
        let node_count =
            u32::try_from(self.nodes.len()).map_err(|_| DetachedReferenceGraphError::LengthOutOfRange {
                resource: "detached reference nodes",
                actual: self.nodes.len(),
            })?;
        let mut encoded = Vec::new();
        push_bytes(&mut encoded, &DETACHED_GRAPH_MAGIC, limits)?;
        push_u16(&mut encoded, DETACHED_GRAPH_VERSION, limits)?;
        push_u16(&mut encoded, 0, limits)?;
        push_u32(&mut encoded, root_count, limits)?;
        push_u32(&mut encoded, node_count, limits)?;
        for root in &self.roots {
            push_u32(&mut encoded, root.value(), limits)?;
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
        enforce_limit("detached graph wire bytes", limits.max_wire_bytes, bytes.len())?;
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
            return Err(DetachedReferenceGraphError::TrailingBytes(cursor.remaining()));
        }
        let graph = Self { roots, nodes };
        graph.validate(schema, limits)?;
        Ok(graph)
    }

    pub(super) fn validate(
        &self,
        schema: &ReferenceSchema,
        limits: DetachedReferenceGraphLimits,
    ) -> Result<(), DetachedReferenceGraphError> {
        enforce_limit("detached reference roots", limits.max_roots as usize, self.roots.len())?;
        enforce_limit("detached reference nodes", limits.max_nodes as usize, self.nodes.len())?;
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
                .ok_or(ReferenceTableError::UnknownConcreteType(node.concrete_type_id))?
                .value();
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
                let target = role.target().value();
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
                return Err(DetachedReferenceGraphError::UnreachableNode { local_id: index + 1 });
            }
            for target in node_edges {
                discover_canonical(*target, &mut discovered, &mut next_expected)?;
            }
        }
        Ok(())
    }
}
