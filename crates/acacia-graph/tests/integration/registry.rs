use std::sync::Arc;

use acacia_graph::{
    DynamicPortPolicy, GraphCapabilities, GraphRegistryError, GraphSchema, GraphSchemaProvider,
    GraphSchemaRegistry, GraphTypeDescriptor, GraphTypeRegistry, NodeCapabilities,
    NodeKindDescriptor, NodeKindRegistry, RegisterOutcome, descriptor,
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
        instance_kind: None,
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
    fn schema(&self) -> GraphSchema {
        GraphSchema {
            domain: descriptor("acacia.test").unwrap(),
            version: 1,
            capabilities: GraphCapabilities::GROUPS | GraphCapabilities::NOTES,
            types: Vec::new(),
            edges: Vec::new(),
            nodes: Vec::new(),
            templates: Vec::new(),
        }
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
