use std::sync::Arc;

use acacia_graph::{
    DynamicPortPolicy, GraphCapabilities, GraphDocument, GraphEndpoint, GraphRegistryError, GraphSchema,
    GraphSchemaProvider, GraphSchemaRegistry, GraphTypeDescriptor, GraphTypeRegistry, NodeCapabilities,
    NodeKindDescriptor, NodeKindRegistry, RegisterOutcome, descriptor,
};

fn type_descriptor(label: &str) -> GraphTypeDescriptor {
    GraphTypeDescriptor {
        variable_type: None,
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
        ordered_children: false,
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
            settings: Vec::new(),
            variable_types: Vec::new(),
            point_surfaces: Vec::new(),
            node_previews: Vec::new(),
            subgraphs: Vec::new(),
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
    let registered = registry.get(&descriptor("acacia.test").unwrap().key);
    assert!(registered.is_some());
    assert!(registered.unwrap().property_choices("missing", None, &[]).is_err());
    assert!(registry.get(&descriptor("acacia.other").unwrap().key).is_none());
    assert!(matches!(
        registry.register(Arc::new(Schema)),
        Err(GraphRegistryError::SchemaConflict(_))
    ));
}

#[test]
fn node_kind_allows_parent_matches_semantic_parents() {
    let mut kind = node_descriptor("Child");
    let parent = descriptor("acacia.test.node.parent").unwrap();
    let other = descriptor("acacia.test.node.other").unwrap();
    assert!(kind.allows_parent(None));
    assert!(!kind.allows_parent(Some(&parent)));

    kind.semantic_parents.push(parent.clone());
    assert!(!kind.allows_parent(None));
    assert!(kind.allows_parent(Some(&parent)));
    assert!(!kind.allows_parent(Some(&other)));
}

#[test]
fn instantiated_nodes_keep_schema_contracts_and_can_be_connected() {
    use acacia_core::{PortCapacity, PortDirection};
    use acacia_graph::{
        EdgeId, GraphEdge, GraphId, GraphValue, PortDescriptor, PortFlags, PortOrientation, PropertyDescriptor,
        validate_core,
    };

    let mut definition = node_descriptor("Blend");
    definition.version = 3;
    definition.ports = [PortDirection::Input, PortDirection::Output]
        .into_iter()
        .enumerate()
        .map(|(index, direction)| PortDescriptor {
            reference: descriptor(if direction == PortDirection::Input {
                "acacia.test.port.input"
            } else {
                "acacia.test.port.output"
            })
            .unwrap(),
            display_name: format!("Port {index}"),
            direction,
            data_type: type_descriptor("Float").reference,
            capacity: if direction == PortDirection::Input {
                PortCapacity::Single
            } else {
                PortCapacity::Multi
            },
            order: index as i32,
            orientation: PortOrientation::Horizontal,
            default_value: Some(GraphValue::F64(0.5)),
            flags: PortFlags::empty(),
        })
        .collect();
    let weight = descriptor("acacia.test.property.weight").unwrap();
    definition.properties.push(PropertyDescriptor {
        reference: weight.clone(),
        display_name: "Weight".into(),
        value_type: type_descriptor("Float").reference,
        default_value: Some(GraphValue::F64(0.75)),
        required: true,
        choices: Vec::new(),
        blank: None,
        element: None,
        choice_source: None,
    });
    let mut first = definition.instantiate([10.0, 20.0], None).unwrap();
    let second = definition.instantiate([250.0, 20.0], None).unwrap();
    assert_eq!(first.kind, definition.reference);
    assert_eq!(first.kind_version, 3);
    assert_eq!(first.position, [10.0, 20.0]);
    assert_eq!(first.properties[&weight.key], GraphValue::F64(0.75));
    for (port, expected) in first.ports.iter().zip(&definition.ports) {
        assert_eq!(port.definition, expected.reference);
        assert_eq!(port.direction, expected.direction);
        assert_eq!(port.data_type, expected.data_type);
        assert_eq!(port.capacity, expected.capacity);
        assert_eq!(port.order, expected.order);
        assert_eq!(port.default_value, expected.default_value);
    }
    first.properties.insert(weight.key.clone(), GraphValue::F64(0.25));
    first.ports[0].default_value = Some(GraphValue::F64(1.0));
    assert_eq!(second.properties[&weight.key], GraphValue::F64(0.75));
    assert_eq!(second.ports[0].default_value, Some(GraphValue::F64(0.5)));
    assert_eq!(definition.ports[0].default_value, Some(GraphValue::F64(0.5)));

    let mut graph = GraphDocument::new(GraphId::new(), descriptor("acacia.test").unwrap(), 1);
    graph.edges.push(GraphEdge {
        id: EdgeId::new(),
        kind: descriptor("acacia.test.edge.value").unwrap(),
        from: GraphEndpoint {
            node: first.id,
            port: Some(first.ports[1].id),
        },
        to: GraphEndpoint {
            node: second.id,
            port: Some(second.ports[0].id),
        },
        order: None,
        properties: Default::default(),
        extensions: Default::default(),
    });
    graph.nodes = vec![first, second];
    let diagnostics = validate_core(&graph);
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
}

#[test]
fn instantiation_does_not_fabricate_required_or_optional_references() {
    use acacia_graph::PropertyDescriptor;

    let mut definition = node_descriptor("Clip");
    for (key, required) in [("acacia.test.clip", true), ("acacia.test.retarget", false)] {
        definition.properties.push(PropertyDescriptor {
            reference: descriptor(key).unwrap(),
            display_name: key.into(),
            value_type: descriptor("acacia.test.asset").unwrap(),
            default_value: None,
            required,
            choices: Vec::new(),
            blank: None,
            element: None,
            choice_source: None,
        });
    }
    let node = definition.instantiate([0.0; 2], None).unwrap();
    assert!(node.properties.is_empty());
}

#[test]
fn instantiation_places_nodes_only_under_declared_semantic_parents() {
    use acacia_graph::{GraphId, NodeInstantiateError, validate_core};

    let mut container = node_descriptor("Container");
    container.reference = descriptor("acacia.test.node.container").unwrap();
    let mut child = node_descriptor("Child");
    child.reference = descriptor("acacia.test.node.child").unwrap();
    child.semantic_parents = vec![container.reference.clone()];
    let top_level = node_descriptor("Constant");

    let parent = container.instantiate([0.0; 2], None).unwrap();
    let stranger = top_level.instantiate([0.0; 2], None).unwrap();
    assert_eq!(
        child.instantiate([0.0; 2], None),
        Err(NodeInstantiateError::ParentRequired {
            kind: child.reference.key.clone()
        })
    );
    assert_eq!(
        child.instantiate([0.0; 2], Some(&stranger)),
        Err(NodeInstantiateError::ParentNotAllowed {
            kind: child.reference.key.clone(),
            parent: top_level.reference.key.clone(),
        })
    );
    assert_eq!(
        top_level.instantiate([0.0; 2], Some(&parent)),
        Err(NodeInstantiateError::ParentNotAllowed {
            kind: top_level.reference.key.clone(),
            parent: container.reference.key.clone(),
        })
    );

    let nested = child.instantiate([4.0, 8.0], Some(&parent)).unwrap();
    assert_eq!(nested.parent, Some(parent.id));
    let mut graph = GraphDocument::new(GraphId::new(), descriptor("acacia.test").unwrap(), 1);
    graph.nodes = vec![parent, nested];
    let diagnostics = validate_core(&graph);
    assert!(!diagnostics.has_errors(), "{diagnostics:?}");
}

#[test]
fn instantiation_rejects_dynamic_ports_outside_the_dynamic_port_policy() {
    use acacia_core::{PortCapacity, PortDirection};
    use acacia_graph::{NodeInstantiateError, PortDescriptor, PortFlags, PortOrientation};

    for (policy, input, output) in [
        (DynamicPortPolicy::None, false, false),
        (DynamicPortPolicy::Inputs, true, false),
        (DynamicPortPolicy::Outputs, false, true),
        (DynamicPortPolicy::InputsAndOutputs, true, true),
    ] {
        assert_eq!(policy.allows(PortDirection::Input), input, "{policy:?}");
        assert_eq!(policy.allows(PortDirection::Output), output, "{policy:?}");
    }

    let mut definition = node_descriptor("Select");
    definition.ports.push(PortDescriptor {
        reference: descriptor("acacia.test.port.branch").unwrap(),
        display_name: "Branch".into(),
        direction: PortDirection::Input,
        data_type: type_descriptor("Float").reference,
        capacity: PortCapacity::Single,
        order: 0,
        orientation: PortOrientation::Horizontal,
        default_value: None,
        flags: PortFlags::DYNAMIC,
    });
    for policy in [DynamicPortPolicy::None, DynamicPortPolicy::Outputs] {
        definition.dynamic_ports = policy;
        assert_eq!(
            definition.instantiate([0.0; 2], None),
            Err(NodeInstantiateError::DynamicPortNotAllowed {
                kind: definition.reference.key.clone(),
                port: definition.ports[0].reference.key.clone(),
                policy,
            })
        );
    }
    for policy in [DynamicPortPolicy::Inputs, DynamicPortPolicy::InputsAndOutputs] {
        definition.dynamic_ports = policy;
        let node = definition.instantiate([0.0; 2], None).unwrap();
        assert_eq!(node.ports.len(), 1);
        assert_eq!(node.ports[0].definition, definition.ports[0].reference);
    }
}

#[test]
fn a_property_field_edits_its_default_else_its_first_choice_else_its_blank() {
    use acacia_graph::{GraphValue, PropertyChoice, PropertyDescriptor};

    let add = descriptor("acacia.test.mode.add").unwrap();
    let mut property = PropertyDescriptor {
        reference: descriptor("acacia.test.property.mode").unwrap(),
        display_name: "Mode".into(),
        value_type: descriptor("acacia.test.mode").unwrap(),
        default_value: None,
        required: true,
        choices: Vec::new(),
        blank: None,
        element: None,
        choice_source: None,
    };
    assert_eq!(property.field_value(), None);
    let blank = GraphValue::String(String::new());
    property.blank = Some(blank.clone());
    assert_eq!(property.field_value(), Some(blank));
    property.choices.push(PropertyChoice {
        value: add.clone(),
        display_name: "Add".into(),
    });
    assert_eq!(property.field_value(), Some(GraphValue::Enum(add.key)));
    property.default_value = Some(GraphValue::F64(1.0));
    assert_eq!(property.field_value(), Some(GraphValue::F64(1.0)));
}

#[test]
fn a_nil_reference_is_a_reference_of_any_kind_that_names_nothing() {
    use acacia_core::AssetId;
    use acacia_graph::{GraphAssetValue, GraphId, GraphValue, NodeId, VariableId};

    let asset = |asset| GraphValue::Asset(GraphAssetValue { asset, expected: None });
    for (nil, named) in [
        (asset(AssetId::NIL), asset(AssetId::new())),
        (GraphValue::Graph(GraphId::NIL), GraphValue::Graph(GraphId::new())),
        (GraphValue::Node(NodeId::NIL), GraphValue::Node(NodeId::new())),
        (
            GraphValue::Variable(VariableId::NIL),
            GraphValue::Variable(VariableId::new()),
        ),
    ] {
        assert!(nil.is_reference() && nil.is_nil_reference(), "{nil:?}");
        assert!(named.is_reference() && !named.is_nil_reference(), "{named:?}");
    }
    for value in [GraphValue::String(String::new()), GraphValue::U64(0)] {
        assert!(!value.is_reference() && !value.is_nil_reference(), "{value:?}");
    }
}

#[test]
fn a_blank_stays_out_of_a_new_node_and_out_of_a_schema_that_declares_none() {
    use acacia_graph::{GraphValue, PropertyDescriptor};

    let mut property = PropertyDescriptor {
        reference: descriptor("acacia.test.property.note").unwrap(),
        display_name: "Note".into(),
        value_type: descriptor("acacia.test.text").unwrap(),
        default_value: None,
        required: true,
        choices: Vec::new(),
        blank: None,
        element: None,
        choice_source: None,
    };
    let bare = serde_json::to_value(&property).unwrap();
    assert!(bare.get("blank").is_none(), "{bare}");
    assert!(bare.get("element").is_none(), "{bare}");
    assert_eq!(serde_json::from_value::<PropertyDescriptor>(bare).unwrap(), property);

    property.blank = Some(GraphValue::String(String::new()));
    property.element = Some(GraphValue::F64(1.0));
    let declared = serde_json::to_value(&property).unwrap();
    assert_eq!(
        serde_json::from_value::<PropertyDescriptor>(declared).unwrap(),
        property
    );

    let mut kind = node_descriptor("Holder");
    kind.properties = vec![property];
    assert!(kind.instantiate([0.0, 0.0], None).unwrap().properties.is_empty());
}

#[test]
fn registry_get_by_key_and_edge_values_expose_registered_entries() {
    let mut types = GraphTypeRegistry::new();
    let expected = type_descriptor("Float");
    types.register(expected.clone()).unwrap();
    assert_eq!(types.get_by_key(&expected.reference.key), Some(&expected));
    assert!(
        types
            .get_by_key(&descriptor("acacia.test.missing").unwrap().key)
            .is_none()
    );

    let mut edges = acacia_graph::EdgeKindRegistry::new();
    let edge = acacia_graph::EdgeKindDescriptor {
        reference: descriptor("acacia.test.edge.flow").unwrap(),
        display_name: "Flow".to_string(),
        properties: Vec::new(),
        port_types: Vec::new(),
    };
    edges.register(edge.clone()).unwrap();
    assert_eq!(edges.values(), &[edge]);
}
