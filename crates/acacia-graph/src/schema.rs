//! What a graph domain offers its authors, as data: the value types its ports
//! carry, the edge kinds that join them, the node kinds a palette lists and
//! the documents a new asset starts as. An editor builds palettes, nodes,
//! edges and new assets from it without knowing the domain.

use acacia_api_desc::{DescriptorKey, DescriptorRef};
use serde::{Deserialize, Serialize};

use crate::descriptor::{descriptor_ref_serde, validate_descriptor_ref};
use crate::{
    DiagnosticSeverity, EdgeKindDescriptor, EdgeKindRegistry, GraphCapabilities, GraphDocument,
    GraphId, GraphRegistryError, GraphTypeDescriptor, GraphTypeRegistry, GraphValue,
    NodeKindDescriptor, NodeKindRegistry, validate_core,
};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphSchema {
    #[serde(with = "descriptor_ref_serde")]
    pub domain: DescriptorRef,
    pub version: u32,
    pub capabilities: GraphCapabilities,
    #[serde(default)]
    pub types: Vec<GraphTypeDescriptor>,
    #[serde(default)]
    pub edges: Vec<EdgeKindDescriptor>,
    #[serde(default)]
    pub nodes: Vec<NodeKindDescriptor>,
    #[serde(default)]
    pub templates: Vec<GraphTemplate>,
}

/// A document a new asset of a domain starts as.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct GraphTemplate {
    #[serde(with = "descriptor_ref_serde")]
    pub reference: DescriptorRef,
    pub display_name: String,
    pub document: GraphDocument,
    /// The document setting that holds the new asset's name, such as the
    /// name of a class the graph generates.
    #[serde(
        default,
        skip_serializing_if = "Option::is_none",
        with = "crate::descriptor::optional_descriptor_ref_serde"
    )]
    pub name_setting: Option<DescriptorRef>,
}

impl GraphTemplate {
    /// The document of a new asset named `name` made from this template,
    /// under an id of its own.
    pub fn instantiate(&self, name: &str) -> GraphDocument {
        let mut document = GraphDocument {
            id: GraphId::new(),
            ..self.document.clone()
        };
        if let Some(setting) = &self.name_setting {
            document
                .settings
                .insert(setting.key.clone(), GraphValue::String(name.to_string()));
        }
        document
    }
}

impl GraphSchema {
    /// Check that every descriptor's id is its key's, that no key names two
    /// different descriptors, and that every template is a valid document
    /// of this domain and version.
    pub fn validate(&self) -> Result<(), GraphRegistryError> {
        validate_descriptor_ref(&self.domain)?;
        let mut types = GraphTypeRegistry::new();
        for descriptor in &self.types {
            types.register(descriptor.clone())?;
        }
        let mut edges = EdgeKindRegistry::new();
        for descriptor in &self.edges {
            edges.register(descriptor.clone())?;
        }
        let mut nodes = NodeKindRegistry::new();
        for descriptor in &self.nodes {
            nodes.register(descriptor.clone())?;
        }
        let mut templates = std::collections::BTreeSet::new();
        for template in &self.templates {
            validate_descriptor_ref(&template.reference)?;
            if !templates.insert(&template.reference.key) {
                return Err(GraphRegistryError::KeyConflict(
                    template.reference.key.clone(),
                ));
            }
            let document = &template.document;
            let message =
                if document.domain != self.domain || document.domain_version != self.version {
                    Some(format!(
                        "it is a document of '{}' version {}",
                        document.domain.key, document.domain_version
                    ))
                } else {
                    validate_core(document)
                        .iter()
                        .find(|diagnostic| diagnostic.severity == DiagnosticSeverity::Error)
                        .map(|diagnostic| diagnostic.message.clone())
                };
            if let Some(message) = message {
                return Err(GraphRegistryError::Template {
                    template: template.reference.key.clone(),
                    message,
                });
            }
        }
        Ok(())
    }

    pub fn node_kind(&self, key: &DescriptorKey) -> Option<&NodeKindDescriptor> {
        self.nodes.iter().find(|node| &node.reference.key == key)
    }

    pub fn template(&self, key: &DescriptorKey) -> Option<&GraphTemplate> {
        self.templates
            .iter()
            .find(|template| &template.reference.key == key)
    }

    pub fn edge_kind(&self, key: &DescriptorKey) -> Option<&EdgeKindDescriptor> {
        self.edges.iter().find(|edge| &edge.reference.key == key)
    }

    /// Whether a node of `kind` holds a nested region: some kind may stand
    /// inside it.
    pub fn holds_region(&self, kind: &DescriptorRef) -> bool {
        self.nodes
            .iter()
            .any(|node| node.semantic_parents.contains(kind))
    }

    /// Whether the children of a node of `kind` are ordered.
    pub fn orders_children(&self, kind: &DescriptorRef) -> bool {
        self.node_kind(&kind.key)
            .is_some_and(|kind| kind.ordered_children)
    }

    /// The edge kind that joins ports of `data_type`: the first that names
    /// the type, else the first that names none.
    pub fn edge_kind_for(&self, data_type: &DescriptorRef) -> Option<&EdgeKindDescriptor> {
        self.edges
            .iter()
            .find(|edge| edge.port_types.contains(data_type))
            .or_else(|| self.edges.iter().find(|edge| edge.port_types.is_empty()))
    }
}
