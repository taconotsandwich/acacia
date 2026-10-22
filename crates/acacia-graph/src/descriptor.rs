use acacia_api_desc::{DescriptorError, DescriptorKey, DescriptorRef};
use bitflags::bitflags;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{
    GraphDiagnostics, GraphDocument, GraphNode, GraphPort, GraphSchema, GraphValue, PortCapacity,
    PortDirection,
};

pub(crate) mod descriptor_ref_serde {
    use super::*;

    pub fn serialize<S>(value: &DescriptorRef, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        value.key.serialize(serializer)
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<DescriptorRef, D::Error>
    where
        D: Deserializer<'de>,
    {
        let key = DescriptorKey::deserialize(deserializer)?;
        Ok(DescriptorRef::new(key))
    }
}

pub(crate) mod optional_descriptor_ref_serde {
    use super::*;

    pub fn serialize<S>(value: &Option<DescriptorRef>, serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        value.as_ref().map(|value| &value.key).serialize(serializer)
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Option<DescriptorRef>, D::Error>
    where
        D: Deserializer<'de>,
    {
        Ok(Option::<DescriptorKey>::deserialize(deserializer)?.map(DescriptorRef::new))
    }
}

pub(crate) mod descriptor_refs_serde {
    use super::*;

    pub fn serialize<S>(values: &[DescriptorRef], serializer: S) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        serializer.collect_seq(values.iter().map(|value| &value.key))
    }

    pub fn deserialize<'de, D>(deserializer: D) -> Result<Vec<DescriptorRef>, D::Error>
    where
        D: Deserializer<'de>,
    {
        Ok(Vec::<DescriptorKey>::deserialize(deserializer)?
            .into_iter()
            .map(DescriptorRef::new)
            .collect())
    }
}

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub struct GraphCapabilities: u32 {
        const VARIABLES = 1 << 0;
        const GROUPS = 1 << 1;
        const NOTES = 1 << 2;
        const NODE_BOUNDARY_EDGES = 1 << 3;
        const DYNAMIC_PORTS = 1 << 4;
        const SUBGRAPH_INTERFACE = 1 << 5;
    }
}

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub struct NodeCapabilities: u32 {
        const SELECTABLE = 1 << 0;
        const MOVABLE = 1 << 1;
        const DELETABLE = 1 << 2;
        const COPYABLE = 1 << 3;
        const DUPLICABLE = 1 << 4;
        const RESIZABLE = 1 << 5;
        const GROUPABLE = 1 << 6;
        const COLLAPSIBLE = 1 << 7;
        const RENAMABLE = 1 << 8;
    }
}

bitflags! {
    #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
    pub struct PortFlags: u32 {
        const DYNAMIC = 1 << 0;
        const OPTIONAL = 1 << 1;
        const HIDDEN = 1 << 2;
        const ADVANCED = 1 << 3;
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PortOrientation {
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphTypeDescriptor {
    #[serde(with = "descriptor_ref_serde")]
    pub reference: DescriptorRef,
    pub display_name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub color: Option<[f32; 4]>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PropertyDescriptor {
    #[serde(with = "descriptor_ref_serde")]
    pub reference: DescriptorRef,
    pub display_name: String,
    #[serde(with = "descriptor_ref_serde")]
    pub value_type: DescriptorRef,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_value: Option<GraphValue>,
    pub required: bool,
    /// The values an enum property may take, in the order an editor offers
    /// them. Empty for a property that is not an enum.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<PropertyChoice>,
}

/// One value an enum property may take.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PropertyChoice {
    #[serde(with = "descriptor_ref_serde")]
    pub value: DescriptorRef,
    pub display_name: String,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct PortDescriptor {
    #[serde(with = "descriptor_ref_serde")]
    pub reference: DescriptorRef,
    pub display_name: String,
    pub direction: PortDirection,
    #[serde(with = "descriptor_ref_serde")]
    pub data_type: DescriptorRef,
    pub capacity: PortCapacity,
    pub order: i32,
    pub orientation: PortOrientation,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub default_value: Option<GraphValue>,
    pub flags: PortFlags,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum DynamicPortPolicy {
    None,
    Inputs,
    Outputs,
    InputsAndOutputs,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct NodeKindDescriptor {
    #[serde(with = "descriptor_ref_serde")]
    pub reference: DescriptorRef,
    pub version: u32,
    pub title: String,
    pub category: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default)]
    pub search_terms: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub documentation: Option<String>,
    #[serde(default)]
    pub ports: Vec<PortDescriptor>,
    #[serde(default)]
    pub properties: Vec<PropertyDescriptor>,
    pub capabilities: NodeCapabilities,
    pub dynamic_ports: DynamicPortPolicy,
    #[serde(default, with = "descriptor_refs_serde")]
    pub semantic_parents: Vec<DescriptorRef>,
    #[serde(default, with = "optional_descriptor_ref_serde")]
    pub view_key: Option<DescriptorRef>,
    /// The kind of node this palette entry creates, when the entry is a
    /// preset of a kind many entries share, such as a call to one method.
    /// `None` creates a node of the entry's own kind.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "optional_descriptor_ref_serde"
    )]
    pub instance_kind: Option<DescriptorRef>,
}

impl NodeKindDescriptor {
    /// A new node at `position` of the kind this entry creates: every
    /// declared port, each with a fresh id, and every property that has a
    /// default set to it.
    pub fn instantiate(&self, position: [f32; 2]) -> GraphNode {
        GraphNode {
            id: crate::NodeId::new(),
            kind: self
                .instance_kind
                .clone()
                .unwrap_or_else(|| self.reference.clone()),
            kind_version: self.version,
            position,
            authored_size: None,
            parent: None,
            properties: self
                .properties
                .iter()
                .filter_map(|property| {
                    let value = property.default_value.clone()?;
                    Some((property.reference.key.clone(), value))
                })
                .collect(),
            ports: self
                .ports
                .iter()
                .map(|port| GraphPort {
                    id: crate::PortId::new(),
                    definition: port.reference.clone(),
                    direction: port.direction,
                    data_type: port.data_type.clone(),
                    capacity: port.capacity,
                    default_value: port.default_value.clone(),
                    order: port.order,
                    extensions: Default::default(),
                })
                .collect(),
            extensions: Default::default(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct EdgeKindDescriptor {
    #[serde(with = "descriptor_ref_serde")]
    pub reference: DescriptorRef,
    pub display_name: String,
    #[serde(default)]
    pub properties: Vec<PropertyDescriptor>,
    /// The port data types an edge of this kind joins. Empty means any type:
    /// an edge of the first such kind joins ports no kind names.
    #[serde(default, with = "descriptor_refs_serde")]
    pub port_types: Vec<DescriptorRef>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConnectionDecision {
    Allowed,
    Rejected { code: String, message: String },
}

/// One end of a proposed connection: a port and the node of the graph it is
/// on.
#[derive(Debug, Clone, Copy)]
pub struct ConnectionEnd<'a> {
    pub node: &'a GraphNode,
    pub port: &'a GraphPort,
}

/// Allow a connection whose ends carry the same data type. A domain whose
/// ports accept more decides in its own
/// [`GraphSchemaProvider::connection_policy`].
pub fn exact_type_connection(
    output: ConnectionEnd<'_>,
    input: ConnectionEnd<'_>,
) -> ConnectionDecision {
    if output.port.data_type == input.port.data_type {
        ConnectionDecision::Allowed
    } else {
        ConnectionDecision::Rejected {
            code: "graph.port_type".to_string(),
            message: format!(
                "port types '{}' and '{}' are not compatible",
                output.port.data_type.key, input.port.data_type.key
            ),
        }
    }
}

/// A graph domain as its editor declares it: the schema it offers authors,
/// and the rules data cannot state.
pub trait GraphSchemaProvider: Send + Sync {
    /// The domain's types, edge kinds, node kinds and templates.
    fn schema(&self) -> GraphSchema;

    /// Report what is wrong with `graph` beyond the core rules.
    fn validate(&self, _graph: &GraphDocument, _out: &mut GraphDiagnostics) {}

    /// Decide whether `output` may feed `input` in `graph`. The editor has
    /// already checked that they are an output and an input on two of its
    /// nodes.
    fn connection_policy(
        &self,
        _graph: &GraphDocument,
        output: ConnectionEnd<'_>,
        input: ConnectionEnd<'_>,
    ) -> ConnectionDecision {
        exact_type_connection(output, input)
    }
}

pub(crate) fn validate_descriptor_ref(reference: &DescriptorRef) -> Result<(), DescriptorError> {
    let expected = reference.key.descriptor_id();
    if reference.id == expected {
        Ok(())
    } else {
        Err(DescriptorError::IdMismatch {
            key: reference.key.clone(),
            expected,
            actual: reference.id,
        })
    }
}

pub fn descriptor(key: &str) -> Result<DescriptorRef, DescriptorError> {
    Ok(DescriptorRef::new(DescriptorKey::new(key)?))
}
