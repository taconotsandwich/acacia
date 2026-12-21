use acacia_core::{PortCapacity, PortDirection};
use acacia_graph::{
    ConnectionDecision, ConnectionEnd, DynamicPortPolicy, EdgeKindDescriptor, GraphCapabilities, GraphDocument,
    GraphId, GraphPointSurface, GraphRegistryError, GraphSchema, GraphSchemaProvider, GraphTemplate,
    GraphTypeDescriptor, GraphValue, NodeCapabilities, NodeKindDescriptor, PortDescriptor, PortFlags, PortOrientation,
    PropertyChoice, PropertyDescriptor, VariableTypeDescriptor, descriptor, exact_type_connection,
};

fn type_descriptor(key: &str, label: &str) -> GraphTypeDescriptor {
    GraphTypeDescriptor {
        variable_type: None,
        reference: descriptor(key).unwrap(),
        display_name: label.to_string(),
        color: None,
    }
}

fn edge(key: &str, port_types: &[&str]) -> EdgeKindDescriptor {
    EdgeKindDescriptor {
        reference: descriptor(key).unwrap(),
        display_name: key.to_string(),
        properties: Vec::new(),
        port_types: port_types.iter().map(|key| descriptor(key).unwrap()).collect(),
    }
}

fn port(key: &str, direction: PortDirection, data_type: &str, order: i32) -> PortDescriptor {
    PortDescriptor {
        reference: descriptor(key).unwrap(),
        display_name: key.to_string(),
        direction,
        data_type: descriptor(data_type).unwrap(),
        capacity: match direction {
            PortDirection::Input => PortCapacity::Single,
            PortDirection::Output => PortCapacity::Multi,
        },
        order,
        orientation: PortOrientation::Horizontal,
        default_value: None,
        flags: PortFlags::empty(),
    }
}

fn blend_node() -> NodeKindDescriptor {
    NodeKindDescriptor {
        reference: descriptor("acacia.test.node.blend").unwrap(),
        version: 2,
        title: "Blend".to_string(),
        category: "Math".to_string(),
        icon: None,
        search_terms: vec!["mix".to_string()],
        documentation: None,
        ports: vec![
            port(
                "acacia.test.port.blend.a",
                PortDirection::Input,
                "acacia.test.type.float",
                0,
            ),
            port(
                "acacia.test.port.blend.result",
                PortDirection::Output,
                "acacia.test.type.float",
                1,
            ),
        ],
        properties: vec![
            PropertyDescriptor {
                reference: descriptor("acacia.test.property.mode").unwrap(),
                display_name: "Mode".to_string(),
                value_type: descriptor("acacia.test.type.mode").unwrap(),
                default_value: Some(GraphValue::Enum(descriptor("acacia.test.mode.add").unwrap().key)),
                required: true,
                choices: vec![
                    PropertyChoice {
                        value: descriptor("acacia.test.mode.add").unwrap(),
                        display_name: "Add".to_string(),
                    },
                    PropertyChoice {
                        value: descriptor("acacia.test.mode.multiply").unwrap(),
                        display_name: "Multiply".to_string(),
                    },
                ],
                blank: None,
                element: None,
                choice_source: None,
            },
            PropertyDescriptor {
                reference: descriptor("acacia.test.property.label").unwrap(),
                display_name: "Label".to_string(),
                value_type: descriptor("acacia.test.type.text").unwrap(),
                default_value: None,
                required: false,
                choices: Vec::new(),
                blank: None,
                element: None,
                choice_source: None,
            },
        ],
        capabilities: NodeCapabilities::SELECTABLE | NodeCapabilities::MOVABLE,
        dynamic_ports: DynamicPortPolicy::None,
        semantic_parents: Vec::new(),
        view_key: None,
        instance_kind: None,
        ordered_children: false,
    }
}

fn template(domain: &str, version: u32) -> GraphTemplate {
    let mut document = GraphDocument::new(GraphId::new(), descriptor(domain).unwrap(), version);
    document.nodes.push(blend_node().instantiate([0.0, 0.0], None).unwrap());
    GraphTemplate {
        reference: descriptor("acacia.test.template.blend").unwrap(),
        display_name: "Blend Graph".to_string(),
        document,
        name_setting: None,
    }
}

fn schema() -> GraphSchema {
    GraphSchema {
        settings: Vec::new(),
        variable_types: Vec::new(),
        point_surfaces: Vec::new(),
        node_previews: Vec::new(),
        subgraphs: Vec::new(),
        domain: descriptor("acacia.test").unwrap(),
        version: 1,
        capabilities: GraphCapabilities::GROUPS,
        types: vec![
            type_descriptor("acacia.test.type.float", "Float"),
            type_descriptor("acacia.test.type.flow", "Flow"),
        ],
        edges: vec![
            edge("acacia.test.edge.flow", &["acacia.test.type.flow"]),
            edge("acacia.test.edge.value", &[]),
        ],
        nodes: vec![blend_node()],
        templates: vec![template("acacia.test", 1)],
    }
}

#[test]
fn a_node_kind_instantiates_its_ports_and_defaults() {
    let kind = blend_node();
    let first = kind.instantiate([4.0, 8.0], None).unwrap();
    let second = kind.instantiate([4.0, 8.0], None).unwrap();

    assert_eq!(first.kind, kind.reference);
    assert_eq!(first.kind_version, 2);
    assert_eq!(first.position, [4.0, 8.0]);
    let ports: Vec<_> = first
        .ports
        .iter()
        .map(|port| (port.definition.key.as_str(), port.direction, port.capacity))
        .collect();
    assert_eq!(
        ports,
        [
            ("acacia.test.port.blend.a", PortDirection::Input, PortCapacity::Single),
            (
                "acacia.test.port.blend.result",
                PortDirection::Output,
                PortCapacity::Multi
            ),
        ]
    );
    assert_eq!(
        first.properties.into_iter().collect::<Vec<_>>(),
        [(
            descriptor("acacia.test.property.mode").unwrap().key,
            GraphValue::Enum(descriptor("acacia.test.mode.add").unwrap().key),
        )]
    );
    assert_ne!(first.id, second.id);
    assert_ne!(first.ports[0].id, second.ports[0].id);
}

#[test]
fn an_edge_kind_is_chosen_by_the_type_it_joins() {
    let schema = schema();
    let flow = descriptor("acacia.test.type.flow").unwrap();
    let float = descriptor("acacia.test.type.float").unwrap();

    assert_eq!(
        schema.edge_kind_for(&flow).unwrap().reference.key.as_str(),
        "acacia.test.edge.flow"
    );
    assert_eq!(
        schema.edge_kind_for(&float).unwrap().reference.key.as_str(),
        "acacia.test.edge.value"
    );
    let typed_only = GraphSchema {
        settings: Vec::new(),
        variable_types: Vec::new(),
        point_surfaces: Vec::new(),
        node_previews: Vec::new(),
        subgraphs: Vec::new(),
        edges: vec![edge("acacia.test.edge.flow", &["acacia.test.type.flow"])],
        ..schema
    };
    assert!(typed_only.edge_kind_for(&float).is_none());
}

#[test]
fn a_schema_validates_its_descriptors_and_templates() {
    schema().validate().unwrap();

    let mut conflicting = schema();
    let mut renamed = blend_node();
    renamed.title = "Renamed".to_string();
    conflicting.nodes.push(renamed);
    assert!(matches!(
        conflicting.validate(),
        Err(GraphRegistryError::KeyConflict(_))
    ));

    let mut foreign = schema();
    foreign.templates = vec![template("acacia.other", 1)];
    assert!(matches!(foreign.validate(), Err(GraphRegistryError::Template { .. })));

    let mut stale = schema();
    stale.templates = vec![template("acacia.test", 3)];
    assert!(matches!(stale.validate(), Err(GraphRegistryError::Template { .. })));
}

#[test]
fn a_template_instantiates_under_a_new_graph_id_named_after_its_asset() {
    let schema = schema();
    let template = schema
        .template(&descriptor("acacia.test.template.blend").unwrap().key)
        .unwrap();
    let document = template.instantiate("Blender");

    assert_ne!(document.id, template.document.id);
    assert_eq!(document.nodes, template.document.nodes);
    assert!(document.settings.is_empty());

    let class_name = descriptor("acacia.test.setting.class_name").unwrap();
    let named = GraphTemplate {
        name_setting: Some(class_name.clone()),
        ..template.clone()
    };
    assert_eq!(
        named.instantiate("Blender").settings.get(&class_name.key),
        Some(&GraphValue::String("Blender".to_string()))
    );
}

#[test]
fn a_preset_entry_creates_a_node_of_the_kind_it_names() {
    let shared = descriptor("acacia.test.node.call").unwrap();
    let preset = NodeKindDescriptor {
        reference: descriptor("acacia.test.call.jump").unwrap(),
        instance_kind: Some(shared.clone()),
        ordered_children: false,
        ..blend_node()
    };

    let node = preset.instantiate([0.0, 0.0], None).unwrap();

    assert_eq!(node.kind, shared);
    assert_eq!(node.ports.len(), 2);
    assert_eq!(
        blend_node().instantiate([0.0, 0.0], None).unwrap().kind,
        blend_node().reference
    );
}

#[test]
fn a_schema_round_trips_through_json() {
    let schema = schema();
    let json = serde_json::to_string(&schema).unwrap();
    assert_eq!(serde_json::from_str::<GraphSchema>(&json).unwrap(), schema);
}

fn surface() -> GraphPointSurface {
    GraphPointSurface {
        node_kind: descriptor("acacia.test.node.blend").unwrap(),
        list: descriptor("acacia.test.property.mode").unwrap(),
        position: "position".to_string(),
        label: Some("clip".to_string()),
        x_range: descriptor("acacia.test.property.label").unwrap(),
        y_range: Some(descriptor("acacia.test.property.label").unwrap()),
    }
}

#[test]
fn what_a_schema_says_about_its_documents_round_trips_through_json() {
    let mut schema = schema();
    schema.settings = blend_node().properties;
    schema.variable_types = vec![VariableTypeDescriptor {
        data_type: descriptor("acacia.test.type.float").unwrap(),
        display_name: "Float".to_string(),
        default_value: Some(GraphValue::F64(0.0)),
    }];
    schema.point_surfaces = vec![surface()];
    schema.types[0].variable_type = Some(descriptor("acacia.test.type.flow").unwrap());
    schema.validate().unwrap();
    let json = serde_json::to_string(&schema).unwrap();
    assert_eq!(serde_json::from_str::<GraphSchema>(&json).unwrap(), schema);
}

#[test]
fn a_point_surface_names_only_what_its_node_kind_declares() {
    let rejected = |surface: GraphPointSurface| {
        let mut schema = schema();
        schema.point_surfaces = vec![surface];
        matches!(schema.validate(), Err(GraphRegistryError::PointSurface { .. }))
    };
    let unknown = descriptor("acacia.test.property.unknown").unwrap();
    assert!(!rejected(surface()));
    assert!(rejected(GraphPointSurface {
        node_kind: descriptor("acacia.test.node.unknown").unwrap(),
        ..surface()
    }));
    assert!(rejected(GraphPointSurface {
        list: unknown.clone(),
        ..surface()
    }));
    assert!(rejected(GraphPointSurface {
        x_range: unknown.clone(),
        ..surface()
    }));
    assert!(rejected(GraphPointSurface {
        y_range: Some(unknown),
        ..surface()
    }));
}

struct Domain;

impl GraphSchemaProvider for Domain {
    fn schema(&self) -> GraphSchema {
        schema()
    }
}

#[test]
fn connections_default_to_ports_of_one_type() {
    let blend = blend_node();
    let mut graph = GraphDocument::new(GraphId::new(), descriptor("acacia.test").unwrap(), 1);
    graph.nodes = vec![
        blend.instantiate([0.0, 0.0], None).unwrap(),
        blend.instantiate([0.0, 0.0], None).unwrap(),
        blend.instantiate([0.0, 0.0], None).unwrap(),
    ];
    graph.nodes[2].ports[0].data_type = descriptor("acacia.test.type.flow").unwrap();
    let end = |node: usize, port: usize| ConnectionEnd {
        node: &graph.nodes[node],
        port: &graph.nodes[node].ports[port],
    };

    assert_eq!(
        Domain.connection_policy(&graph, end(0, 1), end(1, 0)),
        ConnectionDecision::Allowed
    );
    assert!(matches!(
        exact_type_connection(end(0, 1), end(2, 0)),
        ConnectionDecision::Rejected { code, .. } if code == "graph.port_type"
    ));
}

#[test]
fn no_connection_runs_from_a_node_to_itself_unless_a_policy_says_so() {
    let node = blend_node().instantiate([0.0, 0.0], None).unwrap();
    let end = |port: usize| ConnectionEnd {
        node: &node,
        port: &node.ports[port],
    };
    assert!(matches!(
        exact_type_connection(end(1), end(0)),
        ConnectionDecision::Rejected { code, .. } if code == "graph.self_connection"
    ));
}

#[test]
fn edge_kind_lookup_matches_exact_key() {
    let mut schema = schema();
    let first = descriptor("acacia.test.edge.first").unwrap();
    let second = descriptor("acacia.test.edge.second").unwrap();
    let missing = descriptor("acacia.test.edge.missing").unwrap();
    schema.edges = vec![
        edge("acacia.test.edge.first", &[]),
        edge("acacia.test.edge.second", &[]),
    ];

    assert_eq!(
        schema.edge_kind(&first.key).map(|entry| entry.reference.key.clone()),
        Some(first.key)
    );
    assert_eq!(
        schema.edge_kind(&second.key).map(|entry| entry.reference.key.clone()),
        Some(second.key)
    );
    assert!(schema.edge_kind(&missing.key).is_none());
}

#[test]
fn holds_region_is_false_without_semantic_children() {
    let mut schema = schema();
    let leaf = descriptor("acacia.test.node.leaf").unwrap();
    let parent = descriptor("acacia.test.node.parent").unwrap();
    let mut child = blend_node();
    child.semantic_parents = vec![parent.clone()];
    schema.nodes = vec![child];

    assert!(!schema.holds_region(&leaf));
    assert!(schema.holds_region(&parent));
}
