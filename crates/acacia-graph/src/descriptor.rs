use std::path::PathBuf;

use acacia_api_desc::{DescriptorError, DescriptorKey, DescriptorRef};
use bitflags::bitflags;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use acacia_core::{PortCapacity, PortDirection};

use crate::{
    GraphActionError, GraphActionOutcome, GraphContextAction, GraphContextTarget, GraphDiagnostics, GraphDocument,
    GraphNode, GraphPort, GraphSchema, GraphSubgraphDescriptor, GraphValue, PropertyMap,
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
    /// The data type of the document variables a value of this type names,
    /// for a type whose values are references to variables.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "optional_descriptor_ref_serde"
    )]
    pub variable_type: Option<DescriptorRef>,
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
    /// The value a field for this property edits from while it has no default:
    /// it gives the field its kind and is never written to a node until the
    /// author commits an edit.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub blank: Option<GraphValue>,
    /// The value a new element of this list property starts as.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub element: Option<GraphValue>,
    /// Where an editor finds the values this property may take, when they live
    /// in assets the node references rather than in the schema.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub choice_source: Option<PropertyChoiceSource>,
}

/// A property whose choices come from what sibling properties reference. The
/// editor of `domain` reads those assets, so the domain declaring the property
/// need not know how they are written.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PropertyChoiceSource {
    /// The graph domain whose editor reads the assets.
    pub domain: String,
    /// What to read from them, in that editor's own terms.
    pub source: String,
    /// The sibling properties that hold the assets to read.
    pub from: Vec<DescriptorKey>,
    /// A fixed narrowing of `source`, in that editor's own terms.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter: Option<String>,
    /// A sibling property whose value narrows `source` instead of `filter`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub filter_from: Option<DescriptorKey>,
}

/// One value a sourced property may take.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct GraphChoice {
    /// The value's text, as the property's text field parses it.
    pub value: String,
    /// What an author reads it as.
    pub label: String,
}

impl PropertyDescriptor {
    /// What an editor field for this property edits while a node holds no
    /// value for it: its default, else the first of its choices, else its
    /// blank. `None` when the schema does not say what kind of value the
    /// property takes.
    pub fn field_value(&self) -> Option<GraphValue> {
        self.default_value
            .clone()
            .or_else(|| {
                self.choices
                    .first()
                    .map(|choice| GraphValue::Enum(choice.value.key.clone()))
            })
            .or_else(|| self.blank.clone())
    }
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

impl DynamicPortPolicy {
    /// Whether authors may add or remove ports of `direction` on the node.
    pub fn allows(self, direction: PortDirection) -> bool {
        matches!(
            (self, direction),
            (Self::Inputs | Self::InputsAndOutputs, PortDirection::Input)
                | (Self::Outputs | Self::InputsAndOutputs, PortDirection::Output)
        )
    }
}

/// Why a node kind could not be instantiated with the requested placement.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum NodeInstantiateError {
    #[error("node kind '{kind}' must be placed inside one of its semantic parents")]
    ParentRequired { kind: DescriptorKey },
    #[error("node kind '{kind}' cannot be placed inside node kind '{parent}'")]
    ParentNotAllowed { kind: DescriptorKey, parent: DescriptorKey },
    #[error("node kind '{kind}' declares dynamic port '{port}' outside its {policy:?} policy")]
    DynamicPortNotAllowed {
        kind: DescriptorKey,
        port: DescriptorKey,
        policy: DynamicPortPolicy,
    },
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
    /// Whether the order of a node's children means something to the domain,
    /// so that authors arrange it and a compiler may read it.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub ordered_children: bool,
}

impl NodeKindDescriptor {
    /// Whether a node of this kind may stand inside a node of kind `parent`,
    /// or at the top level for `None`.
    pub fn allows_parent(&self, parent: Option<&DescriptorRef>) -> bool {
        match parent {
            None => self.semantic_parents.is_empty(),
            Some(parent) => self.semantic_parents.contains(parent),
        }
    }

    /// A new node at `position` of the kind this entry creates, with fresh
    /// node and port ids: every declared port, and every property that has a
    /// default set to it. Required properties without defaults stay unset
    /// until the author supplies them.
    ///
    /// A kind with `semantic_parents` exists only inside a node of one of
    /// those kinds, and a kind without them only at the top level, so
    /// `parent` must match. A port flagged [`PortFlags::DYNAMIC`] must lie in
    /// a direction `dynamic_ports` allows.
    pub fn instantiate(
        &self,
        position: [f32; 2],
        parent: Option<&GraphNode>,
    ) -> Result<GraphNode, NodeInstantiateError> {
        let kind = || self.reference.key.clone();
        match parent {
            None if !self.semantic_parents.is_empty() => {
                return Err(NodeInstantiateError::ParentRequired { kind: kind() });
            }
            Some(parent) if !self.semantic_parents.contains(&parent.kind) => {
                return Err(NodeInstantiateError::ParentNotAllowed {
                    kind: kind(),
                    parent: parent.kind.key.clone(),
                });
            }
            _ => {}
        }
        if let Some(port) = self
            .ports
            .iter()
            .find(|port| port.flags.contains(PortFlags::DYNAMIC) && !self.dynamic_ports.allows(port.direction))
        {
            return Err(NodeInstantiateError::DynamicPortNotAllowed {
                kind: kind(),
                port: port.reference.key.clone(),
                policy: self.dynamic_ports,
            });
        }
        Ok(GraphNode {
            id: crate::NodeId::new(),
            kind: self.instance_kind.clone().unwrap_or_else(|| self.reference.clone()),
            kind_version: self.version,
            position,
            authored_size: None,
            parent: parent.map(|parent| parent.id),
            order: None,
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
        })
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

impl EdgeKindDescriptor {
    /// What a new edge of this kind holds: every property that has a default.
    /// Required properties without defaults stay unset until the author
    /// supplies them.
    pub fn default_properties(&self) -> PropertyMap {
        self.properties
            .iter()
            .filter_map(|property| {
                let value = property.default_value.clone()?;
                Some((property.reference.key.clone(), value))
            })
            .collect()
    }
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

/// Refuse a connection from a node to itself. A domain whose edges may loop
/// allows it in its own [`GraphSchemaProvider::connection_policy`].
pub fn refuse_self_connection(output: ConnectionEnd<'_>, input: ConnectionEnd<'_>) -> Option<ConnectionDecision> {
    (output.node.id == input.node.id).then(|| ConnectionDecision::Rejected {
        code: "graph.self_connection".to_string(),
        message: "a node cannot connect to itself".to_string(),
    })
}

/// Allow a connection between two nodes whose ends carry the same data type. A
/// domain whose ports accept more decides in its own
/// [`GraphSchemaProvider::connection_policy`].
pub fn exact_type_connection(output: ConnectionEnd<'_>, input: ConnectionEnd<'_>) -> ConnectionDecision {
    if let Some(refused) = refuse_self_connection(output, input) {
        refused
    } else if output.port.data_type == input.port.data_type {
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

/// Error returned when resolving sourced property choices for a graph domain.
#[derive(Debug, thiserror::Error)]
pub enum PropertyChoicesError {
    #[error("this domain offers no choices from '{name}'")]
    UnsupportedSource { name: String },
    #[error("cannot read {}: {source}", path.display())]
    ReadAsset {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
    #[error("cannot read {}: {source}", path.display())]
    ParseAsset {
        path: PathBuf,
        #[source]
        source: Box<dyn std::error::Error + Send + Sync>,
    },
    #[error("{0}")]
    Domain(#[source] Box<dyn std::error::Error + Send + Sync>),
}

/// A graph domain as its editor declares it: the schema it offers authors,
/// and the rules data cannot state.
pub trait GraphSchemaProvider: Send + Sync {
    /// The domain's types, edge kinds, node kinds and templates.
    fn schema(&self) -> GraphSchema;

    /// Report what is wrong with `graph` beyond the core rules.
    fn validate(&self, _graph: &GraphDocument, _out: &mut GraphDiagnostics) {}

    /// Decide whether `output` may feed `input` in `graph`. The editor has
    /// already checked that they are an output and an input of its nodes,
    /// which may be one node.
    fn connection_policy(
        &self,
        _graph: &GraphDocument,
        output: ConnectionEnd<'_>,
        input: ConnectionEnd<'_>,
    ) -> ConnectionDecision {
        exact_type_connection(output, input)
    }

    /// The values `source` offers, read from `files`: the sources of the assets
    /// a [`PropertyChoiceSource`] of this domain names.
    fn property_choices(
        &self,
        source: &str,
        _filter: Option<&str>,
        _files: &[PathBuf],
    ) -> Result<Vec<GraphChoice>, PropertyChoicesError> {
        Err(PropertyChoicesError::UnsupportedSource {
            name: source.to_string(),
        })
    }

    /// Describe how `subgraph` exposes itself when instantiated as a node, or
    /// `None` when the domain exposes no subgraph interface for it.
    fn subgraph_descriptor(&self, _subgraph: &GraphDocument) -> Option<GraphSubgraphDescriptor> {
        None
    }

    /// Custom context menu actions offered for `target` in `graph`.
    fn context_actions(&self, _graph: &GraphDocument, _target: &GraphContextTarget) -> Vec<GraphContextAction> {
        Vec::new()
    }

    /// Execute a custom context menu action offered by [`Self::context_actions`].
    fn execute_context_action(
        &self,
        _graph: &GraphDocument,
        action_id: &str,
        _target: &GraphContextTarget,
    ) -> Result<GraphActionOutcome, GraphActionError> {
        Err(GraphActionError::UnknownAction {
            id: action_id.to_owned(),
        })
    }

    /// Dynamic search entries offered for `query` in `graph` beyond the static
    /// node kinds declared in [`Self::schema`].
    fn search_entries(&self, _graph: &GraphDocument, _query: &str) -> Vec<NodeKindDescriptor> {
        Vec::new()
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
