use std::sync::Arc;

use acacia_graph::{
    descriptor, ConnectionDecision, DynamicPortPolicy, EdgeKindRegistry, GraphCapabilities,
    GraphDiagnostics, GraphDocument, GraphEndpoint, GraphRegistryError, GraphSchemaProvider,
    GraphSchemaRegistry, GraphTypeDescriptor, GraphTypeRegistry, NodeCapabilities,
    NodeKindDescriptor, NodeKindRegistry, RegisterOutcome,
};

fn type_descriptor(label: &str) -> GraphTypeDescriptor {
    GraphTypeDescriptor {
        reference: descriptor("acacia.test.float").unwrap(),
        display_name: label.to_string(),
        color: Some([0.2, 0.6, 1.0, 1.0]),
    }
}

fn node_descriptor(title: &str) -> NodeKindDescriptor {
    NodeKindDescriptor {
        reference: descriptor("acacia.test.node.constant").unwrap(),
        version: 1,
        title: title.to_string(),
        category: "Test".to_string(),
        icon: None,
        search_terms: vec!["constant".to_string()],
        documentation: None,
        ports: Vec::new(),
        properties: Vec::new(),
        capabilities: NodeCapabilities::SELECTABLE | NodeCapabilities::MOVABLE,
        dynamic_ports: DynamicPortPolicy::None,
        semantic_parents: Vec::new(),
        view_key: None,
    }
}

#[test]
fn descriptor_identity_is_uuid_v5_from_canonical_key() {
    let reference = descriptor("acacia.test.node.constant").unwrap();
    assert_eq!(reference.id, reference.key.descriptor_id());
    assert_eq!(reference, descriptor("acacia.test.node.constant").unwrap());
}

#[test]
fn graph_registries_are_idempotent_but_reject_conflicts() {
    let mut types = GraphTypeRegistry::new();
    assert_eq!(
        types.register(type_descriptor("Float")).unwrap(),
        RegisterOutcome::Registered
    );
    assert_eq!(
        types.register(type_descriptor("Float")).unwrap(),
        RegisterOutcome::AlreadyRegistered
    );
    assert!(matches!(
        types.register(type_descriptor("Different")),
        Err(GraphRegistryError::KeyConflict(_))
    ));

    let mut nodes = NodeKindRegistry::new();
    nodes.register(node_descriptor("Constant")).unwrap();
    assert!(matches!(
        nodes.register(node_descriptor("Changed")),
        Err(GraphRegistryError::KeyConflict(_))
    ));
}

struct Schema;

impl GraphSchemaProvider for Schema {
    fn domain(&self) -> acacia_graph::DescriptorRef {
        descriptor("acacia.test").unwrap()
    }

    fn version(&self) -> u32 {
        1
    }

    fn capabilities(&self) -> GraphCapabilities {
        GraphCapabilities::GROUPS | GraphCapabilities::NOTES
    }

    fn register_types(&self, _types: &mut GraphTypeRegistry) {}

    fn register_edges(&self, _edges: &mut EdgeKindRegistry) {}

    fn register_nodes(&self, _nodes: &mut NodeKindRegistry) {}

    fn validate(&self, _graph: &GraphDocument, _out: &mut GraphDiagnostics) {}

    fn connection_policy(
        &self,
        _graph: &GraphDocument,
        _output: GraphEndpoint,
        _input: GraphEndpoint,
    ) -> ConnectionDecision {
        ConnectionDecision::Allowed
    }
}

#[test]
fn schema_registry_rejects_two_providers_for_one_domain() {
    let mut registry = GraphSchemaRegistry::new();
    registry.register(Arc::new(Schema)).unwrap();
    assert_eq!(registry.len(), 1);
    assert!(matches!(
        registry.register(Arc::new(Schema)),
        Err(GraphRegistryError::SchemaConflict(_))
    ));
}
