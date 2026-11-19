use std::collections::BTreeMap;

use acacia_core::AssetId;
use acacia_graph::{
    GraphAssetValue, GraphCapabilities, GraphId, GraphListValue, GraphMapValue, GraphPointSurface,
    GraphVariable, NodeCapabilities, NodeKindDescriptor, OpaqueTable, PropertyDescriptor,
    VariableId, VariableScope, VariableTypeDescriptor, descriptor,
};

use super::*;

const DOMAIN: &str = "acacia.test";
const NODE_FLAT: &str = "acacia.test.node.flat";
const NODE_PLANE: &str = "acacia.test.node.plane";
const NODE_LINE: &str = "acacia.test.node.line";
const SAMPLES: &str = "acacia.test.property.samples";
const X_RANGE: &str = "acacia.test.property.x_range";
const Y_RANGE: &str = "acacia.test.property.y_range";
const SPEED: &str = "acacia.test.setting.speed";
const WEIGHT: &str = "acacia.test.setting.weight";
const FLOAT: &str = "acacia.test.type.float";
const TRIGGER: &str = "acacia.test.type.trigger";

fn declared(key: &str, value_type: &str, default_value: Option<GraphValue>) -> PropertyDescriptor {
    PropertyDescriptor {
        reference: descriptor(key).unwrap(),
        display_name: descriptor_label(&DescriptorKey::new(key).unwrap()).to_string(),
        value_type: descriptor(value_type).unwrap(),
        default_value,
        required: false,
        choices: Vec::new(),
        blank: None,
        element: None,
        choice_source: None,
    }
}

fn kind(key: &str, properties: Vec<PropertyDescriptor>) -> NodeKindDescriptor {
    NodeKindDescriptor {
        reference: descriptor(key).unwrap(),
        version: 1,
        title: key.to_string(),
        category: "Test".to_string(),
        icon: None,
        search_terms: Vec::new(),
        documentation: None,
        ports: Vec::new(),
        properties,
        capabilities: NodeCapabilities::SELECTABLE | NodeCapabilities::MOVABLE,
        dynamic_ports: acacia_graph::DynamicPortPolicy::None,
        semantic_parents: Vec::new(),
        view_key: None,
        instance_kind: None,
        ordered_children: false,
    }
}

fn surface(node_kind: &str, y_range: Option<&str>) -> GraphPointSurface {
    GraphPointSurface {
        node_kind: descriptor(node_kind).unwrap(),
        list: descriptor(SAMPLES).unwrap(),
        position: "at".to_string(),
        label: Some("clip".to_string()),
        x_range: descriptor(X_RANGE).unwrap(),
        y_range: y_range.map(|key| descriptor(key).unwrap()),
    }
}

fn schema() -> GraphSchema {
    let plane = |key| {
        kind(
            key,
            vec![
                PropertyDescriptor {
                    blank: Some(samples(Vec::new()).1),
                    ..declared(SAMPLES, "acacia.test.type.list", None)
                },
                declared(
                    X_RANGE,
                    "acacia.test.type.range",
                    Some(GraphValue::Vec2([0.0, 1.0])),
                ),
                declared(
                    Y_RANGE,
                    "acacia.test.type.range",
                    Some(GraphValue::Vec2([0.0, 1.0])),
                ),
            ],
        )
    };
    GraphSchema {
        domain: descriptor(DOMAIN).unwrap(),
        version: 1,
        capabilities: GraphCapabilities::empty(),
        types: Vec::new(),
        edges: Vec::new(),
        nodes: vec![
            kind(NODE_FLAT, Vec::new()),
            plane(NODE_PLANE),
            plane(NODE_LINE),
        ],
        templates: Vec::new(),
        settings: vec![
            declared(SPEED, "acacia.test.type.number", Some(GraphValue::F64(1.5))),
            // A number between 0 and 1 reads as a slider on a node's card.
            declared(
                WEIGHT,
                "acacia.test.type.number",
                Some(GraphValue::F64(0.5)),
            ),
        ],
        variable_types: vec![
            VariableTypeDescriptor {
                data_type: descriptor(FLOAT).unwrap(),
                display_name: "Float".to_string(),
                default_value: Some(GraphValue::F64(0.25)),
            },
            VariableTypeDescriptor {
                data_type: descriptor(TRIGGER).unwrap(),
                display_name: "Trigger".to_string(),
                default_value: None,
            },
        ],
        point_surfaces: vec![surface(NODE_PLANE, Some(Y_RANGE)), surface(NODE_LINE, None)],
    }
}

fn document(nodes: Vec<GraphNode>, variables: Vec<GraphVariable>) -> GraphDocument {
    let mut graph = GraphDocument::new(GraphId::new(), descriptor(DOMAIN).unwrap(), 1);
    graph.nodes = nodes;
    graph.variables = variables;
    graph
}

fn variable(name: &str, data_type: &str, order: i32, default_value: Option<f64>) -> GraphVariable {
    GraphVariable {
        id: VariableId::new(),
        name: name.to_string(),
        data_type: descriptor(data_type).unwrap(),
        scope: VariableScope::Input,
        default_value: default_value.map(GraphValue::F64),
        order,
        extensions: OpaqueTable::new(),
    }
}

fn node(kind: &str, properties: Vec<(&str, GraphValue)>) -> GraphNode {
    GraphNode {
        id: NodeId::new(),
        kind: descriptor(kind).unwrap(),
        kind_version: 1,
        position: [0.0, 0.0],
        authored_size: None,
        parent: None,
        order: None,
        properties: properties
            .into_iter()
            .map(|(key, value)| (DescriptorKey::new(key).unwrap(), value))
            .collect(),
        ports: Vec::new(),
        extensions: Default::default(),
    }
}

fn element(fields: Vec<(&str, GraphValue)>) -> GraphValue {
    GraphValue::Map(GraphMapValue {
        value_type: descriptor("acacia.test.type.sample").unwrap(),
        values: fields
            .into_iter()
            .map(|(field, value)| (field.to_string(), value))
            .collect::<BTreeMap<_, _>>(),
    })
}

fn samples(values: Vec<GraphValue>) -> (&'static str, GraphValue) {
    (
        SAMPLES,
        GraphValue::List(GraphListValue {
            element_type: descriptor("acacia.test.type.sample").unwrap(),
            values,
        }),
    )
}

fn plane(graph: &GraphDocument) -> Option<GraphPointPlane> {
    graph_point_plane(
        graph,
        Some(&schema()),
        &[GraphElementId::Node(graph.nodes[0].id)],
    )
}

#[test]
fn a_document_projects_rows_for_its_settings_and_variables_in_order() {
    let later = variable("Later", TRIGGER, 2, None);
    let earlier = variable("Earlier", FLOAT, 1, Some(0.25));
    let mut graph = document(Vec::new(), vec![later.clone(), earlier.clone()]);
    graph
        .settings
        .insert(DescriptorKey::new(SPEED).unwrap(), GraphValue::F64(3.0));
    let mut projection = GraphProjector::default()
        .project(&graph, &HashSet::new())
        .unwrap();
    assert!(projection.properties.is_empty());

    projection.add_document_rows(&graph, Some(&schema()));
    let settings = &projection.properties[projection.settings.clone()];
    let shape = settings
        .iter()
        .map(|row| (row.property.as_str(), row.value.as_str(), row.control_kind))
        .collect::<Vec<_>>();
    assert_eq!(shape, [(SPEED, "3", "text"), (WEIGHT, "0.5", "text")]);
    assert!(settings.iter().all(|row| row.owner == graph.id.uuid()));

    let rows = &projection.properties[projection.variables.clone()];
    let shape = rows
        .iter()
        .map(|row| {
            (
                row.owner,
                row.property.as_str(),
                row.label.as_str(),
                row.value.as_str(),
                row.removable,
            )
        })
        .collect::<Vec<_>>();
    assert_eq!(
        shape,
        [
            (earlier.id.uuid(), VARIABLE_NAME, "Float", "Earlier", true),
            (earlier.id.uuid(), "default", "Default", "0.25", false),
            (later.id.uuid(), VARIABLE_NAME, "Trigger", "Later", true),
        ]
    );
}

#[test]
fn a_document_without_a_schema_projects_no_document_rows() {
    let graph = document(Vec::new(), vec![variable("Float", FLOAT, 0, Some(0.0))]);
    let mut projection = GraphProjector::default()
        .project(&graph, &HashSet::new())
        .unwrap();
    projection.add_document_rows(&graph, None);
    assert!(projection.properties.is_empty());
    assert!(projection.settings.is_empty() && projection.variables.is_empty());

    let mut undeclared = schema();
    undeclared.settings.clear();
    undeclared.variable_types.clear();
    projection.add_document_rows(&graph, Some(&undeclared));
    assert!(projection.properties.is_empty());
    assert!(graph_variable_types(None).is_empty());
    assert_eq!(
        graph_variable_types(Some(&schema()))
            .into_iter()
            .map(|offered| offered.label)
            .collect::<Vec<_>>(),
        ["Float", "Trigger"]
    );
}

#[test]
fn a_field_naming_a_variable_reads_as_its_name() {
    let held = variable("Alpha", FLOAT, 0, Some(0.0));
    let gone = VariableId::new();
    let field = |value| vec![("k.field", GraphValue::Variable(value))];
    let read = |value: VariableId, variables: &[GraphVariable]| {
        let node = node(NODE_FLAT, field(value));
        let layout = node_layout(&node, [0.0, 0.0], None);
        let rows = node_property_rows(&node, layout, None, variables);
        (rows[0].control_kind, rows[0].value.clone())
    };
    let variables = [held.clone()];
    assert_eq!(read(held.id, &variables), ("enum", "Alpha".to_string()));
    assert_eq!(
        read(VariableId::NIL, &variables),
        ("enum", "None".to_string())
    );
    assert_eq!(read(gone, &variables), ("enum", "Missing".to_string()));
}

#[test]
fn a_map_element_flattens_into_a_header_and_a_row_per_field() {
    let alpha = variable("Alpha", FLOAT, 0, Some(0.0));
    let holder = node(
        NODE_FLAT,
        vec![samples(vec![element(vec![
            ("at", GraphValue::F64(0.25)),
            ("drive", GraphValue::Variable(alpha.id)),
            ("bone_index", GraphValue::U64(3)),
        ])])],
    );
    let layout = node_layout(&holder, [0.0, 0.0], None);
    let rows = node_property_rows(&holder, layout, None, std::slice::from_ref(&alpha));
    let shape = rows
        .iter()
        .map(|row| (row.control_kind, row.label.as_str(), row.value.as_str()))
        .collect::<Vec<_>>();
    assert_eq!(
        shape,
        [
            (
                "list",
                descriptor_label(&DescriptorKey::new(SAMPLES).unwrap()),
                "1"
            ),
            ("header", "Element 0", ""),
            ("text", "At", "0.25"),
            ("text", "Bone Index", "3"),
            ("enum", "Drive", "Alpha"),
        ]
    );
    assert_eq!(
        list_element(&rows[1].property),
        Some((SAMPLES, 0, Vec::new()))
    );
    assert_eq!(
        list_element(&rows[2].property),
        Some((SAMPLES, 0, vec!["at"]))
    );
    assert_eq!(rows[4].owner, holder.id.uuid());
    assert!(
        rows[4].y + PROPERTY_ROW_HEIGHT <= layout.y + layout.height,
        "the card's height counts every field row"
    );
}

#[test]
fn a_selected_node_places_its_elements_on_the_plane_its_schema_declares() {
    let clip = AssetId::new();
    let graph = document(
        vec![node(
            NODE_PLANE,
            vec![
                samples(vec![
                    element(vec![
                        ("at", GraphValue::Vec2([0.5, 1.0])),
                        (
                            "clip",
                            GraphValue::Asset(GraphAssetValue {
                                asset: clip,
                                expected: None,
                            }),
                        ),
                    ]),
                    element(vec![
                        ("at", GraphValue::Vec2([-1.0, 2.0])),
                        (
                            "clip",
                            GraphValue::Asset(GraphAssetValue {
                                asset: AssetId::NIL,
                                expected: None,
                            }),
                        ),
                    ]),
                    element(vec![("elsewhere", GraphValue::F64(0.0))]),
                ]),
                (X_RANGE, GraphValue::Vec2([0.0, 1.0])),
                (Y_RANGE, GraphValue::Vec2([0.0, 2.0])),
            ],
        )],
        Vec::new(),
    );
    let plane = plane(&graph).unwrap();
    assert_eq!(plane.node, graph.nodes[0].id);
    assert_eq!(plane.list, SAMPLES);
    assert_eq!(plane.position, "at");
    assert!(plane.two_axes);
    // The second sample's x stands outside the range, so the plane widens to it.
    assert_eq!(plane.x_range, [-1.0, 1.0]);
    assert_eq!(plane.y_range, [0.0, 2.0]);
    assert_eq!(
        plane.points.len(),
        2,
        "an element with no position is no point"
    );
    assert_eq!(plane.points[0].index, 0);
    assert_eq!(plane.points[0].position, [0.5, 1.0]);
    assert_eq!(plane.points[0].normalized, [0.75, 0.5]);
    assert_eq!(plane.points[0].label, clip.to_string());
    assert!(plane.points[0].label_asset);
    assert_eq!(plane.points[1].index, 1);
    assert_eq!(plane.points[1].normalized, [0.0, 1.0]);
    assert_eq!(plane.points[1].label, "");
    assert!(!plane.points[1].label_asset, "a nil label is no asset");
    let ranges = plane
        .range_rows
        .iter()
        .map(|row| (row.property.as_str(), row.owner))
        .collect::<Vec<_>>();
    assert_eq!(
        ranges,
        [
            (X_RANGE, graph.nodes[0].id.uuid()),
            (Y_RANGE, graph.nodes[0].id.uuid())
        ]
    );
}

#[test]
fn a_single_axis_plane_centres_its_points_and_shows_one_range() {
    let graph = document(
        vec![node(
            NODE_LINE,
            vec![samples(vec![element(vec![("at", GraphValue::F64(0.25))])])],
        )],
        Vec::new(),
    );
    let plane = plane(&graph).unwrap();
    assert!(!plane.two_axes);
    assert_eq!(plane.points[0].normalized, [0.25, 0.5]);
    assert_eq!(plane.range_rows.len(), 1);
    assert_eq!(plane.range_rows[0].property, X_RANGE);
}

#[test]
fn only_one_selected_node_of_a_declaring_kind_has_a_plane() {
    let line = node(NODE_LINE, Vec::new());
    let flat = node(NODE_FLAT, Vec::new());
    let (line_id, flat_id) = (line.id, flat.id);
    let graph = document(vec![line, flat], Vec::new());
    let schema = schema();
    let for_selection = |selected: &[GraphElementId]| {
        graph_point_plane(&graph, Some(&schema), selected).map(|plane| plane.points.len())
    };
    assert_eq!(for_selection(&[GraphElementId::Node(line_id)]), Some(0));
    assert_eq!(for_selection(&[GraphElementId::Node(flat_id)]), None);
    assert_eq!(for_selection(&[]), None);
    assert_eq!(
        for_selection(&[GraphElementId::Node(line_id), GraphElementId::Node(flat_id)]),
        None
    );
    assert_eq!(
        graph_point_plane(&graph, None, &[GraphElementId::Node(line_id)]),
        None
    );
}
