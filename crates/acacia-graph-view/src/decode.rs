use std::collections::{HashMap, HashSet};

use uuid::Uuid;

use crate::{
    GraphViewAsset, GraphViewDescriptor, GraphViewEdge, GraphViewEdgeId, GraphViewElementId,
    GraphViewEndpoint, GraphViewGraphId, GraphViewGroup, GraphViewGroupId, GraphViewNode,
    GraphViewNodeId, GraphViewNote, GraphViewNoteId, GraphViewPort, GraphViewPortCapacity,
    GraphViewPortDirection, GraphViewPortId, GraphViewVariable, GraphViewVariableId,
    GraphViewVariableScope,
};

pub const GRAPH_VIEW_BINARY_MAGIC: [u8; 8] = *b"ACGVIEW\0";
pub const GRAPH_VIEW_BINARY_VERSION: u16 = 1;

const MAX_ASSET_BYTES: usize = 128 * 1024 * 1024;
const MAX_STRING_BYTES: usize = 1024 * 1024;
const MAX_COLLECTION_ITEMS: usize = 1_000_000;

#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum GraphViewDecodeError {
    #[error("GraphView asset is {actual} bytes; the maximum is {maximum}")]
    AssetTooLarge { actual: usize, maximum: usize },
    #[error("GraphView asset header is truncated")]
    TruncatedHeader,
    #[error("GraphView asset magic is invalid")]
    InvalidMagic,
    #[error("GraphView binary version {actual} is unsupported; expected {expected}")]
    UnsupportedVersion { expected: u16, actual: u16 },
    #[error("GraphView binary flags must be zero, got {actual:#06x}")]
    UnsupportedFlags { actual: u16 },
    #[error("GraphView asset is truncated at byte {offset}; needed {needed} more byte(s)")]
    Truncated { offset: usize, needed: usize },
    #[error("GraphView {field} has invalid tag {actual}")]
    InvalidTag { field: &'static str, actual: u8 },
    #[error("GraphView {field} string length {actual} exceeds {maximum}")]
    StringTooLong {
        field: &'static str,
        actual: usize,
        maximum: usize,
    },
    #[error("GraphView {field} is not valid UTF-8")]
    InvalidUtf8 { field: &'static str },
    #[error("GraphView {field} count {actual} exceeds {maximum}")]
    TooManyItems {
        field: &'static str,
        actual: usize,
        maximum: usize,
    },
    #[error("GraphView {field} id must not be nil")]
    NilId { field: &'static str },
    #[error("GraphView element id {id} occurs more than once")]
    DuplicateElementId { id: Uuid },
    #[error("GraphView descriptor key for {field} is invalid: {key:?}")]
    InvalidDescriptorKey { field: &'static str, key: String },
    #[error("GraphView {field} contains a non-finite or negative geometry value")]
    InvalidGeometry { field: &'static str },
    #[error("GraphView {field} contains a non-finite color component")]
    InvalidColor { field: &'static str },
    #[error("GraphView {field} references missing or mismatched element {id}")]
    InvalidReference { field: &'static str, id: Uuid },
    #[error("GraphView asset has {remaining} trailing byte(s)")]
    TrailingBytes { remaining: usize },
}

/// Decode and fully validate an immutable runtime graph presentation asset.
///
/// This is intentionally one-way. Encoding and topology construction are
/// available only from the build-side `acacia-graph-view-build` crate.
pub fn decode_graph_view_asset(bytes: &[u8]) -> Result<GraphViewAsset, GraphViewDecodeError> {
    if bytes.len() > MAX_ASSET_BYTES {
        return Err(GraphViewDecodeError::AssetTooLarge {
            actual: bytes.len(),
            maximum: MAX_ASSET_BYTES,
        });
    }
    if bytes.len() < GRAPH_VIEW_BINARY_MAGIC.len() + 4 {
        return Err(GraphViewDecodeError::TruncatedHeader);
    }
    let mut cursor = Cursor::new(bytes);
    if cursor.read_array::<8>()? != GRAPH_VIEW_BINARY_MAGIC {
        return Err(GraphViewDecodeError::InvalidMagic);
    }
    let version = cursor.read_u16()?;
    if version != GRAPH_VIEW_BINARY_VERSION {
        return Err(GraphViewDecodeError::UnsupportedVersion {
            expected: GRAPH_VIEW_BINARY_VERSION,
            actual: version,
        });
    }
    let flags = cursor.read_u16()?;
    if flags != 0 {
        return Err(GraphViewDecodeError::UnsupportedFlags { actual: flags });
    }

    let graph_id = GraphViewGraphId::from_uuid(cursor.read_required_uuid("graph")?);
    let domain = cursor.read_descriptor("domain")?;
    let domain_version = cursor.read_u32()?;
    let title = cursor.read_string("title")?;

    let node_count = cursor.read_count("nodes")?;
    let mut nodes = Vec::with_capacity(node_count);
    for _ in 0..node_count {
        let id = GraphViewNodeId::from_uuid(cursor.read_required_uuid("node")?);
        let descriptor = cursor.read_descriptor("node")?;
        let category = cursor.read_string("node category")?;
        let icon = cursor.read_optional_string("node icon")?;
        let summary = cursor.read_optional_string("node summary")?;
        let position = cursor.read_vec2()?;
        validate_position(position, "node position")?;
        let size = cursor.read_vec2()?;
        validate_size(size, "node size")?;
        let parent = cursor
            .read_optional_uuid("node parent")?
            .map(GraphViewNodeId::from_uuid);
        let port_count = cursor.read_count("node ports")?;
        let mut ports = Vec::with_capacity(port_count);
        for _ in 0..port_count {
            let id = GraphViewPortId::from_uuid(cursor.read_required_uuid("port")?);
            let descriptor = cursor.read_descriptor("port")?;
            let data_type = cursor.read_descriptor("port data type")?;
            let direction = match cursor.read_u8()? {
                0 => GraphViewPortDirection::Input,
                1 => GraphViewPortDirection::Output,
                actual => {
                    return Err(GraphViewDecodeError::InvalidTag {
                        field: "port direction",
                        actual,
                    })
                }
            };
            let capacity = match cursor.read_u8()? {
                0 => GraphViewPortCapacity::None,
                1 => GraphViewPortCapacity::Single,
                2 => GraphViewPortCapacity::Multi,
                actual => {
                    return Err(GraphViewDecodeError::InvalidTag {
                        field: "port capacity",
                        actual,
                    })
                }
            };
            let order = cursor.read_i32()?;
            let value_preview = cursor.read_optional_string("port value preview")?;
            ports.push(GraphViewPort {
                id,
                descriptor,
                data_type,
                direction,
                capacity,
                order,
                value_preview,
            });
        }
        nodes.push(GraphViewNode {
            id,
            descriptor,
            category,
            icon,
            summary,
            position,
            size,
            parent,
            ports,
        });
    }

    let edge_count = cursor.read_count("edges")?;
    let mut edges = Vec::with_capacity(edge_count);
    for _ in 0..edge_count {
        edges.push(GraphViewEdge {
            id: GraphViewEdgeId::from_uuid(cursor.read_required_uuid("edge")?),
            descriptor: cursor.read_descriptor("edge")?,
            from: cursor.read_endpoint("edge from")?,
            to: cursor.read_endpoint("edge to")?,
            order: cursor.read_optional_i32("edge order")?,
        });
    }

    let variable_count = cursor.read_count("variables")?;
    let mut variables = Vec::with_capacity(variable_count);
    for _ in 0..variable_count {
        let id = GraphViewVariableId::from_uuid(cursor.read_required_uuid("variable")?);
        let name = cursor.read_string("variable name")?;
        let data_type = cursor.read_descriptor("variable data type")?;
        let scope = match cursor.read_u8()? {
            0 => GraphViewVariableScope::Local,
            1 => GraphViewVariableScope::Input,
            2 => GraphViewVariableScope::Output,
            actual => {
                return Err(GraphViewDecodeError::InvalidTag {
                    field: "variable scope",
                    actual,
                })
            }
        };
        let order = cursor.read_i32()?;
        let value_preview = cursor.read_optional_string("variable value preview")?;
        variables.push(GraphViewVariable {
            id,
            name,
            data_type,
            scope,
            order,
            value_preview,
        });
    }

    let group_count = cursor.read_count("groups")?;
    let mut groups = Vec::with_capacity(group_count);
    for _ in 0..group_count {
        let id = GraphViewGroupId::from_uuid(cursor.read_required_uuid("group")?);
        let title = cursor.read_string("group title")?;
        let bounds = cursor.read_vec4()?;
        validate_rect(bounds, "group bounds")?;
        let member_count = cursor.read_count("group members")?;
        let mut members = Vec::with_capacity(member_count);
        for _ in 0..member_count {
            members.push(GraphViewNodeId::from_uuid(
                cursor.read_required_uuid("group member")?,
            ));
        }
        groups.push(GraphViewGroup {
            id,
            title,
            bounds,
            members,
        });
    }

    let note_count = cursor.read_count("notes")?;
    let mut notes = Vec::with_capacity(note_count);
    for _ in 0..note_count {
        let id = GraphViewNoteId::from_uuid(cursor.read_required_uuid("note")?);
        let title = cursor.read_optional_string("note title")?;
        let text = cursor.read_string("note text")?;
        let position = cursor.read_vec2()?;
        validate_position(position, "note position")?;
        let size = cursor.read_vec2()?;
        validate_size(size, "note size")?;
        notes.push(GraphViewNote {
            id,
            title,
            text,
            position,
            size,
        });
    }

    if cursor.remaining() != 0 {
        return Err(GraphViewDecodeError::TrailingBytes {
            remaining: cursor.remaining(),
        });
    }

    let element_ids = validate_topology(&nodes, &edges, &variables, &groups, &notes)?;
    Ok(GraphViewAsset {
        graph_id,
        domain,
        domain_version,
        title,
        nodes,
        edges,
        variables,
        groups,
        notes,
        element_ids,
    })
}

fn validate_topology(
    nodes: &[GraphViewNode],
    edges: &[GraphViewEdge],
    variables: &[GraphViewVariable],
    groups: &[GraphViewGroup],
    notes: &[GraphViewNote],
) -> Result<HashSet<GraphViewElementId>, GraphViewDecodeError> {
    let mut element_ids = HashSet::new();
    let mut node_ids = HashSet::new();
    let mut port_owners = HashMap::new();
    let mut port_directions = HashMap::new();

    for node in nodes {
        insert_element(&mut element_ids, GraphViewElementId::Node(node.id))?;
        node_ids.insert(node.id);
        for port in &node.ports {
            insert_element(&mut element_ids, GraphViewElementId::Port(port.id))?;
            port_owners.insert(port.id, node.id);
            port_directions.insert(port.id, port.direction);
        }
    }
    for node in nodes {
        if let Some(parent) = node.parent {
            if parent == node.id || !node_ids.contains(&parent) {
                return Err(GraphViewDecodeError::InvalidReference {
                    field: "node parent",
                    id: parent.uuid(),
                });
            }
        }
    }

    for edge in edges {
        insert_element(&mut element_ids, GraphViewElementId::Edge(edge.id))?;
        validate_endpoint(edge.from, "edge from", &node_ids, &port_owners)?;
        validate_endpoint(edge.to, "edge to", &node_ids, &port_owners)?;
        match (edge.from.port, edge.to.port) {
            (Some(from), Some(to)) => {
                if port_directions.get(&from) != Some(&GraphViewPortDirection::Output) {
                    return Err(GraphViewDecodeError::InvalidReference {
                        field: "edge output port",
                        id: from.uuid(),
                    });
                }
                if port_directions.get(&to) != Some(&GraphViewPortDirection::Input) {
                    return Err(GraphViewDecodeError::InvalidReference {
                        field: "edge input port",
                        id: to.uuid(),
                    });
                }
            }
            (None, None) => {}
            (Some(port), None) | (None, Some(port)) => {
                return Err(GraphViewDecodeError::InvalidReference {
                    field: "mixed edge endpoint",
                    id: port.uuid(),
                })
            }
        }
    }

    for variable in variables {
        insert_element(&mut element_ids, GraphViewElementId::Variable(variable.id))?;
    }
    for group in groups {
        insert_element(&mut element_ids, GraphViewElementId::Group(group.id))?;
        let mut members = HashSet::new();
        for member in &group.members {
            if !node_ids.contains(member) || !members.insert(*member) {
                return Err(GraphViewDecodeError::InvalidReference {
                    field: "group member",
                    id: member.uuid(),
                });
            }
        }
    }
    for note in notes {
        insert_element(&mut element_ids, GraphViewElementId::Note(note.id))?;
    }
    Ok(element_ids)
}

fn insert_element(
    elements: &mut HashSet<GraphViewElementId>,
    element: GraphViewElementId,
) -> Result<(), GraphViewDecodeError> {
    if elements.insert(element) {
        Ok(())
    } else {
        Err(GraphViewDecodeError::DuplicateElementId { id: element.uuid() })
    }
}

fn validate_endpoint(
    endpoint: GraphViewEndpoint,
    field: &'static str,
    node_ids: &HashSet<GraphViewNodeId>,
    port_owners: &HashMap<GraphViewPortId, GraphViewNodeId>,
) -> Result<(), GraphViewDecodeError> {
    if !node_ids.contains(&endpoint.node) {
        return Err(GraphViewDecodeError::InvalidReference {
            field,
            id: endpoint.node.uuid(),
        });
    }
    if let Some(port) = endpoint.port {
        if port_owners.get(&port) != Some(&endpoint.node) {
            return Err(GraphViewDecodeError::InvalidReference {
                field,
                id: port.uuid(),
            });
        }
    }
    Ok(())
}

fn validate_position(value: [f32; 2], field: &'static str) -> Result<(), GraphViewDecodeError> {
    if value.iter().all(|component| component.is_finite()) {
        Ok(())
    } else {
        Err(GraphViewDecodeError::InvalidGeometry { field })
    }
}

fn validate_size(value: [f32; 2], field: &'static str) -> Result<(), GraphViewDecodeError> {
    if value
        .iter()
        .all(|component| component.is_finite() && *component >= 0.0)
    {
        Ok(())
    } else {
        Err(GraphViewDecodeError::InvalidGeometry { field })
    }
}

fn validate_rect(value: [f32; 4], field: &'static str) -> Result<(), GraphViewDecodeError> {
    if value.iter().all(|component| component.is_finite()) && value[2] >= 0.0 && value[3] >= 0.0 {
        Ok(())
    } else {
        Err(GraphViewDecodeError::InvalidGeometry { field })
    }
}

struct Cursor<'a> {
    bytes: &'a [u8],
    offset: usize,
}

impl<'a> Cursor<'a> {
    const fn new(bytes: &'a [u8]) -> Self {
        Self { bytes, offset: 0 }
    }

    fn remaining(&self) -> usize {
        self.bytes.len().saturating_sub(self.offset)
    }

    fn read_array<const N: usize>(&mut self) -> Result<[u8; N], GraphViewDecodeError> {
        let end = self
            .offset
            .checked_add(N)
            .filter(|end| *end <= self.bytes.len())
            .ok_or(GraphViewDecodeError::Truncated {
                offset: self.offset,
                needed: N.saturating_sub(self.remaining()),
            })?;
        let value = self.bytes[self.offset..end]
            .try_into()
            .expect("length checked");
        self.offset = end;
        Ok(value)
    }

    fn read_u8(&mut self) -> Result<u8, GraphViewDecodeError> {
        Ok(self.read_array::<1>()?[0])
    }

    fn read_u16(&mut self) -> Result<u16, GraphViewDecodeError> {
        Ok(u16::from_le_bytes(self.read_array()?))
    }

    fn read_u32(&mut self) -> Result<u32, GraphViewDecodeError> {
        Ok(u32::from_le_bytes(self.read_array()?))
    }

    fn read_i32(&mut self) -> Result<i32, GraphViewDecodeError> {
        Ok(i32::from_le_bytes(self.read_array()?))
    }

    fn read_f32(&mut self) -> Result<f32, GraphViewDecodeError> {
        Ok(f32::from_le_bytes(self.read_array()?))
    }

    fn read_vec2(&mut self) -> Result<[f32; 2], GraphViewDecodeError> {
        Ok([self.read_f32()?, self.read_f32()?])
    }

    fn read_vec4(&mut self) -> Result<[f32; 4], GraphViewDecodeError> {
        Ok([
            self.read_f32()?,
            self.read_f32()?,
            self.read_f32()?,
            self.read_f32()?,
        ])
    }

    fn read_count(&mut self, field: &'static str) -> Result<usize, GraphViewDecodeError> {
        let count = self.read_u32()? as usize;
        if count > MAX_COLLECTION_ITEMS {
            return Err(GraphViewDecodeError::TooManyItems {
                field,
                actual: count,
                maximum: MAX_COLLECTION_ITEMS,
            });
        }
        Ok(count)
    }

    fn read_required_uuid(&mut self, field: &'static str) -> Result<Uuid, GraphViewDecodeError> {
        let uuid = Uuid::from_bytes(self.read_array()?);
        if uuid.is_nil() {
            Err(GraphViewDecodeError::NilId { field })
        } else {
            Ok(uuid)
        }
    }

    fn read_optional_uuid(
        &mut self,
        field: &'static str,
    ) -> Result<Option<Uuid>, GraphViewDecodeError> {
        match self.read_u8()? {
            0 => Ok(None),
            1 => self.read_required_uuid(field).map(Some),
            actual => Err(GraphViewDecodeError::InvalidTag { field, actual }),
        }
    }

    fn read_string(&mut self, field: &'static str) -> Result<String, GraphViewDecodeError> {
        let length = self.read_u32()? as usize;
        if length > MAX_STRING_BYTES {
            return Err(GraphViewDecodeError::StringTooLong {
                field,
                actual: length,
                maximum: MAX_STRING_BYTES,
            });
        }
        let end = self
            .offset
            .checked_add(length)
            .filter(|end| *end <= self.bytes.len())
            .ok_or(GraphViewDecodeError::Truncated {
                offset: self.offset,
                needed: length.saturating_sub(self.remaining()),
            })?;
        let value = std::str::from_utf8(&self.bytes[self.offset..end])
            .map_err(|_| GraphViewDecodeError::InvalidUtf8 { field })?
            .to_owned();
        self.offset = end;
        Ok(value)
    }

    fn read_optional_string(
        &mut self,
        field: &'static str,
    ) -> Result<Option<String>, GraphViewDecodeError> {
        match self.read_u8()? {
            0 => Ok(None),
            1 => self.read_string(field).map(Some),
            actual => Err(GraphViewDecodeError::InvalidTag { field, actual }),
        }
    }

    fn read_optional_i32(
        &mut self,
        field: &'static str,
    ) -> Result<Option<i32>, GraphViewDecodeError> {
        match self.read_u8()? {
            0 => Ok(None),
            1 => self.read_i32().map(Some),
            actual => Err(GraphViewDecodeError::InvalidTag { field, actual }),
        }
    }

    fn read_descriptor(
        &mut self,
        field: &'static str,
    ) -> Result<GraphViewDescriptor, GraphViewDecodeError> {
        let key = self.read_string(field)?;
        if key.is_empty() || key.trim() != key || key.chars().any(char::is_control) {
            return Err(GraphViewDecodeError::InvalidDescriptorKey { field, key });
        }
        let label = self.read_string(field)?;
        let color = match self.read_u8()? {
            0 => None,
            1 => {
                let color = self.read_vec4()?;
                if !color.iter().all(|component| component.is_finite()) {
                    return Err(GraphViewDecodeError::InvalidColor { field });
                }
                Some(color)
            }
            actual => return Err(GraphViewDecodeError::InvalidTag { field, actual }),
        };
        Ok(GraphViewDescriptor { key, label, color })
    }

    fn read_endpoint(
        &mut self,
        field: &'static str,
    ) -> Result<GraphViewEndpoint, GraphViewDecodeError> {
        Ok(GraphViewEndpoint {
            node: GraphViewNodeId::from_uuid(self.read_required_uuid(field)?),
            port: self
                .read_optional_uuid(field)?
                .map(GraphViewPortId::from_uuid),
        })
    }
}
