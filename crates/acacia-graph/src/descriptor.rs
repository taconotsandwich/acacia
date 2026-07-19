use acacia_api_desc::{DescriptorError, DescriptorKey, DescriptorRef};
use bitflags::bitflags;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use crate::{
    GraphDiagnostics, GraphDocument, GraphEndpoint, GraphValue, PortCapacity, PortDirection,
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

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PortOrientation {
    Horizontal,
    Vertical,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GraphTypeDescriptor {
    pub reference: DescriptorRef,
    pub display_name: String,
    pub color: Option<[f32; 4]>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PropertyDescriptor {
    pub reference: DescriptorRef,
    pub display_name: String,
    pub value_type: DescriptorRef,
    pub default_value: Option<GraphValue>,
    pub required: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PortDescriptor {
    pub reference: DescriptorRef,
    pub display_name: String,
    pub direction: PortDirection,
    pub data_type: DescriptorRef,
    pub capacity: PortCapacity,
    pub order: i32,
    pub orientation: PortOrientation,
    pub default_value: Option<GraphValue>,
    pub flags: PortFlags,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DynamicPortPolicy {
    None,
    Inputs,
    Outputs,
    InputsAndOutputs,
}

#[derive(Debug, Clone, PartialEq)]
pub struct NodeKindDescriptor {
    pub reference: DescriptorRef,
    pub version: u32,
    pub title: String,
    pub category: String,
    pub icon: Option<String>,
    pub search_terms: Vec<String>,
    pub documentation: Option<String>,
    pub ports: Vec<PortDescriptor>,
    pub properties: Vec<PropertyDescriptor>,
    pub capabilities: NodeCapabilities,
    pub dynamic_ports: DynamicPortPolicy,
    pub semantic_parents: Vec<DescriptorRef>,
    pub view_key: Option<DescriptorRef>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct EdgeKindDescriptor {
    pub reference: DescriptorRef,
    pub display_name: String,
    pub properties: Vec<PropertyDescriptor>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectionDecision {
    Allowed,
    Rejected { code: String, message: String },
}

pub trait GraphSchemaProvider: Send + Sync {
    fn domain(&self) -> DescriptorRef;
    fn version(&self) -> u32;
    fn capabilities(&self) -> GraphCapabilities;
    fn register_types(&self, types: &mut crate::GraphTypeRegistry);
    fn register_edges(&self, edges: &mut crate::EdgeKindRegistry);
    fn register_nodes(&self, nodes: &mut crate::NodeKindRegistry);
    fn validate(&self, graph: &GraphDocument, out: &mut GraphDiagnostics);

    fn connection_policy(
        &self,
        graph: &GraphDocument,
        output: GraphEndpoint,
        input: GraphEndpoint,
    ) -> ConnectionDecision;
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
