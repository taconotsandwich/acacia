use acacia_api_desc::{DescriptorError, DescriptorId, DescriptorKey, DescriptorRef};
use acacia_core::{AssetId, PortCapacity, PortDirection};

use crate::{
    DynamicPortPolicy, EdgeKindDescriptor, GraphCapabilities, GraphDocument, GraphId, GraphNodePreviewMode,
    GraphNodePreviewSpec, GraphRegistryError, GraphSchema, GraphSchemaProvider, GraphSubgraphDescriptor,
    GraphSubgraphPort, GraphSubgraphSpec, GraphTypeDescriptor, GraphValue, NodeCapabilities, NodeKindDescriptor,
    PortDescriptor, PortFlags, PortOrientation, PropertyDescriptor, descriptor,
};

const DOMAIN: &str = "acacia.test";
const PREVIEW_NODE: &str = "acacia.test.node.preview";
const SUBGRAPH_NODE: &str = "acacia.test.node.subgraph";
const SUBGRAPH_ASSET_PROP: &str = "acacia.test.property.subgraph_asset";

fn sample_schema() -> GraphSchema {
    GraphSchema {
        domain: descriptor(DOMAIN).unwrap(),
        version: 0,
        capabilities: GraphCapabilities::SUBGRAPH_INTERFACE,
        types: Vec::new(),
        edges: Vec::new(),
        nodes: vec![
            NodeKindDescriptor {
                reference: descriptor(PREVIEW_NODE).unwrap(),
                version: 0,
                title: "Preview".to_string(),
                category: "Test".to_string(),
                icon: None,
                search_terms: Vec::new(),
                documentation: None,
                ports: Vec::new(),
                properties: Vec::new(),
                capabilities: NodeCapabilities::SELECTABLE,
                dynamic_ports: DynamicPortPolicy::None,
                semantic_parents: Vec::new(),
                view_key: None,
                instance_kind: None,
                ordered_children: false,
            },
            NodeKindDescriptor {
                reference: descriptor(SUBGRAPH_NODE).unwrap(),
                version: 0,
                title: "Subgraph".to_string(),
                category: "Test".to_string(),
                icon: None,
                search_terms: Vec::new(),
                documentation: None,
                ports: Vec::new(),
                properties: vec![PropertyDescriptor {
                    reference: descriptor(SUBGRAPH_ASSET_PROP).unwrap(),
                    display_name: "Graph Asset".to_string(),
                    value_type: descriptor("acacia.test.type.asset").unwrap(),
                    default_value: None,
                    required: true,
                    choices: Vec::new(),
                    blank: None,
                    element: None,
                    choice_source: None,
                }],
                capabilities: NodeCapabilities::SELECTABLE,
                dynamic_ports: DynamicPortPolicy::None,
                semantic_parents: Vec::new(),
                view_key: None,
                instance_kind: None,
                ordered_children: false,
            },
        ],
        templates: Vec::new(),
        settings: Vec::new(),
        variable_types: Vec::new(),
        point_surfaces: Vec::new(),
        node_previews: Vec::new(),
        subgraphs: Vec::new(),
    }
}

#[test]
fn validate_accepts_declared_node_previews_and_subgraphs() {
    let mut schema = sample_schema();
    schema.node_previews.push(GraphNodePreviewSpec {
        node_kind: descriptor(PREVIEW_NODE).unwrap(),
        mode: GraphNodePreviewMode::Texture2D,
    });
    schema.subgraphs.push(GraphSubgraphSpec {
        node_kind: descriptor(SUBGRAPH_NODE).unwrap(),
        asset_property: descriptor(SUBGRAPH_ASSET_PROP).unwrap(),
    });

    schema.validate().unwrap();
    assert_eq!(
        schema.node_preview_mode(&DescriptorKey::new(PREVIEW_NODE).unwrap()),
        GraphNodePreviewMode::Texture2D
    );
    assert_eq!(
        schema.node_preview_mode(&DescriptorKey::new(SUBGRAPH_NODE).unwrap()),
        GraphNodePreviewMode::None
    );
    assert_eq!(
        schema
            .subgraph_spec(&DescriptorKey::new(SUBGRAPH_NODE).unwrap())
            .unwrap()
            .asset_property
            .key
            .as_str(),
        SUBGRAPH_ASSET_PROP
    );
    assert!(
        schema
            .subgraph_spec(&DescriptorKey::new(PREVIEW_NODE).unwrap())
            .is_none()
    );
}

#[test]
fn validate_rejects_unknown_node_preview_kind_and_bad_descriptor_id() {
    let mut missing_kind = sample_schema();
    missing_kind.node_previews.push(GraphNodePreviewSpec {
        node_kind: descriptor("acacia.test.node.missing").unwrap(),
        mode: GraphNodePreviewMode::Summary,
    });
    assert!(matches!(
        missing_kind.validate(),
        Err(GraphRegistryError::NodePreview { ref node_kind, .. }) if node_kind.as_str() == "acacia.test.node.missing"
    ));

    let mut bad_id = sample_schema();
    bad_id.node_previews.push(GraphNodePreviewSpec {
        node_kind: DescriptorRef {
            key: DescriptorKey::new(PREVIEW_NODE).unwrap(),
            id: DescriptorId::from_uuid(uuid::Uuid::new_v4()),
        },
        mode: GraphNodePreviewMode::Summary,
    });
    assert!(matches!(
        bad_id.validate(),
        Err(GraphRegistryError::Descriptor(DescriptorError::IdMismatch { .. }))
    ));
}

#[test]
fn validate_rejects_invalid_subgraph_specs() {
    let mut missing_kind = sample_schema();
    missing_kind.subgraphs.push(GraphSubgraphSpec {
        node_kind: descriptor("acacia.test.node.missing").unwrap(),
        asset_property: descriptor(SUBGRAPH_ASSET_PROP).unwrap(),
    });
    assert!(matches!(
        missing_kind.validate(),
        Err(GraphRegistryError::Subgraph { ref node_kind, .. }) if node_kind.as_str() == "acacia.test.node.missing"
    ));

    let mut missing_prop = sample_schema();
    missing_prop.subgraphs.push(GraphSubgraphSpec {
        node_kind: descriptor(SUBGRAPH_NODE).unwrap(),
        asset_property: descriptor("acacia.test.property.missing").unwrap(),
    });
    assert!(matches!(
        missing_prop.validate(),
        Err(GraphRegistryError::Subgraph { ref node_kind, ref message })
            if node_kind.as_str() == SUBGRAPH_NODE && message.contains("acacia.test.property.missing")
    ));

    let mut bad_prop_id = sample_schema();
    bad_prop_id.subgraphs.push(GraphSubgraphSpec {
        node_kind: descriptor(SUBGRAPH_NODE).unwrap(),
        asset_property: DescriptorRef {
            key: DescriptorKey::new(SUBGRAPH_ASSET_PROP).unwrap(),
            id: DescriptorId::from_uuid(uuid::Uuid::new_v4()),
        },
    });
    assert!(matches!(
        bad_prop_id.validate(),
        Err(GraphRegistryError::Descriptor(DescriptorError::IdMismatch { .. }))
    ));
}

#[test]
fn schema_omits_empty_previews_and_subgraphs_and_defaults_on_deserialize() {
    let schema = sample_schema();
    let encoded = serde_json::to_value(&schema).unwrap();
    let object = encoded.as_object().unwrap();
    assert!(!object.contains_key("node_previews"));
    assert!(!object.contains_key("subgraphs"));

    let decoded: GraphSchema = serde_json::from_value(encoded).unwrap();
    assert!(decoded.node_previews.is_empty());
    assert!(decoded.subgraphs.is_empty());
    assert_eq!(decoded, schema);
}

#[test]
fn preview_mode_and_subgraph_descriptor_round_trip() {
    assert_eq!(GraphNodePreviewMode::default(), GraphNodePreviewMode::None);
    for mode in [
        GraphNodePreviewMode::None,
        GraphNodePreviewMode::Texture2D,
        GraphNodePreviewMode::Summary,
    ] {
        let encoded = serde_json::to_string(&mode).unwrap();
        let decoded: GraphNodePreviewMode = serde_json::from_str(&encoded).unwrap();
        assert_eq!(decoded, mode);
    }

    let descriptor_value = GraphSubgraphDescriptor {
        asset_id: AssetId::new(),
        title: "Utility Blend".to_string(),
        category: "Subgraphs".to_string(),
        ports: vec![GraphSubgraphPort {
            direction: PortDirection::Input,
            name: "factor".to_string(),
            data_type: descriptor("acacia.test.type.float").unwrap(),
            default_value: Some(GraphValue::F64(0.5)),
        }],
    };
    let encoded = serde_json::to_value(&descriptor_value).unwrap();
    let decoded: GraphSubgraphDescriptor = serde_json::from_value(encoded).unwrap();
    assert_eq!(decoded, descriptor_value);
}

struct DefaultProvider;

impl GraphSchemaProvider for DefaultProvider {
    fn schema(&self) -> GraphSchema {
        sample_schema()
    }
}

#[test]
fn schema_provider_default_extension_methods_return_empty_and_unknown_action() {
    let provider = DefaultProvider;
    let graph = GraphDocument::new(GraphId::new(), descriptor(DOMAIN).unwrap(), 0);
    let target = crate::GraphContextTarget::Canvas { position: [10.0, 20.0] };

    assert!(provider.subgraph_descriptor(&graph).is_none());
    assert!(provider.context_actions(&graph, &target).is_empty());
    assert!(provider.search_entries(&graph, "preview").is_empty());
    assert!(matches!(
        provider.execute_context_action(&graph, "test.action", &target),
        Err(crate::GraphActionError::UnknownAction { ref id }) if id == "test.action"
    ));
}

#[test]
fn validate_rejects_undeclared_port_and_edge_types() {
    let declared_type = descriptor("acacia.test.type.float").unwrap();
    let missing_type = descriptor("acacia.test.type.missing").unwrap();

    let mut ok_schema = sample_schema();
    ok_schema.types.push(GraphTypeDescriptor {
        reference: declared_type.clone(),
        display_name: "Float".to_string(),
        color: None,
        variable_type: None,
    });
    ok_schema.edges.push(EdgeKindDescriptor {
        reference: descriptor("acacia.test.edge.data").unwrap(),
        display_name: "Data".to_string(),
        properties: Vec::new(),
        port_types: vec![declared_type.clone()],
    });
    ok_schema.nodes[0].ports.push(PortDescriptor {
        reference: descriptor("acacia.test.port.value").unwrap(),
        display_name: "Value".to_string(),
        direction: PortDirection::Input,
        data_type: declared_type.clone(),
        capacity: PortCapacity::Single,
        order: 0,
        orientation: PortOrientation::Horizontal,
        default_value: None,
        flags: PortFlags::empty(),
    });
    ok_schema.validate().unwrap();

    let mut bad_edge = ok_schema.clone();
    bad_edge.edges[0].port_types.push(missing_type.clone());
    assert!(matches!(
        bad_edge.validate(),
        Err(GraphRegistryError::EdgePortType { ref edge_kind, ref data_type })
            if edge_kind.as_str() == "acacia.test.edge.data" && data_type.as_str() == "acacia.test.type.missing"
    ));

    let mut bad_port = ok_schema.clone();
    bad_port.nodes[0].ports[0].data_type = missing_type;
    assert!(matches!(
        bad_port.validate(),
        Err(GraphRegistryError::NodePortType { ref node_kind, ref port, ref data_type })
            if node_kind.as_str() == PREVIEW_NODE
                && port.as_str() == "acacia.test.port.value"
                && data_type.as_str() == "acacia.test.type.missing"
    ));

    let mut bad_port_id = ok_schema.clone();
    bad_port_id.nodes[0].ports[0].reference = DescriptorRef {
        key: DescriptorKey::new("acacia.test.port.value").unwrap(),
        id: DescriptorId::from_uuid(uuid::Uuid::new_v4()),
    };
    assert!(matches!(
        bad_port_id.validate(),
        Err(GraphRegistryError::Descriptor(DescriptorError::IdMismatch { .. }))
    ));

    let mut bad_edge_type_id = ok_schema;
    bad_edge_type_id.edges[0].port_types[0] = DescriptorRef {
        key: DescriptorKey::new("acacia.test.type.float").unwrap(),
        id: DescriptorId::from_uuid(uuid::Uuid::new_v4()),
    };
    assert!(matches!(
        bad_edge_type_id.validate(),
        Err(GraphRegistryError::Descriptor(DescriptorError::IdMismatch { .. }))
    ));
}
