//! Editor schema provider for the `"acacia.animation2d"` graph domain.

use std::collections::{BTreeMap, HashSet};
use std::sync::LazyLock;

use acacia_core::{AssetId, PortCapacity, PortDirection};
use acacia_graph::{
    ConnectionDecision, ConnectionEnd, DynamicPortPolicy, EdgeId, EdgeKindDescriptor, GRAPH_REQUIRED_PROPERTY,
    GraphAssetValue, GraphCapabilities, GraphDiagnostics, GraphDocument, GraphEdge, GraphEndpoint, GraphId,
    GraphListValue, GraphMapValue, GraphNode, GraphPointSurface, GraphSchema, GraphSchemaProvider, GraphTemplate,
    GraphTypeDescriptor, GraphValue, NodeCapabilities, NodeId, NodeKindDescriptor, OpaqueTable, PortDescriptor,
    PortFlags, PortOrientation, PropertyDescriptor, PropertyMap, VariableId, VariableTypeDescriptor, descriptor,
};

use super::compiler::check;
use super::keys::{
    ANIMATION_GRAPH_2D_DOMAIN_VERSION, AnimationGraph2DDescriptorKeys as Keys, animation_graph_2d_domain,
};

static NODE_KINDS_2D: LazyLock<Vec<NodeKindDescriptor>> = LazyLock::new(build_nodes);
static TEMPLATE_2D: LazyLock<GraphTemplate> = LazyLock::new(rest_pose_template);

#[derive(Debug, Clone, Copy, Default)]
pub struct AnimationGraph2DSchema;

impl AnimationGraph2DSchema {
    pub const fn new() -> Self {
        Self
    }
}

impl GraphSchemaProvider for AnimationGraph2DSchema {
    fn schema(&self) -> GraphSchema {
        GraphSchema {
            settings: settings(),
            variable_types: variable_types(),
            point_surfaces: point_surfaces(),
            node_previews: Vec::new(),
            subgraphs: Vec::new(),
            domain: animation_graph_2d_domain(),
            version: ANIMATION_GRAPH_2D_DOMAIN_VERSION,
            capabilities: GraphCapabilities::VARIABLES | GraphCapabilities::GROUPS | GraphCapabilities::NOTES,
            types: types(),
            edges: vec![EdgeKindDescriptor {
                reference: descriptor(Keys::EDGE_POSE).expect("static 2D pose edge descriptor"),
                display_name: "Pose".into(),
                properties: Vec::new(),
                port_types: Vec::new(),
            }],
            nodes: NODE_KINDS_2D.clone(),
            templates: vec![TEMPLATE_2D.clone()],
        }
    }

    fn validate(&self, graph: &GraphDocument, out: &mut GraphDiagnostics) {
        let mut found = GraphDiagnostics::new();
        if let Err(failure) = check(graph, &mut found) {
            found.extend(failure.diagnostics);
        }
        out.extend(
            found
                .into_vec()
                .into_iter()
                .filter(|diag| diag.code != GRAPH_REQUIRED_PROPERTY),
        );
    }

    fn connection_policy(
        &self,
        graph: &GraphDocument,
        output: ConnectionEnd<'_>,
        input: ConnectionEnd<'_>,
    ) -> ConnectionDecision {
        let (from, to) = (output.port, input.port);
        if from.direction != PortDirection::Output || to.direction != PortDirection::Input {
            return ConnectionDecision::Rejected {
                code: "animation2d.connection_direction".into(),
                message: "a pose edge must run from an output port to an input port".into(),
            };
        }
        if from.data_type.key != to.data_type.key {
            return ConnectionDecision::Rejected {
                code: "animation2d.connection_type".into(),
                message: format!(
                    "cannot connect a '{}' output to a '{}' input",
                    from.data_type.key, to.data_type.key
                ),
            };
        }
        if reaches(graph, input.node.id, output.node.id) {
            return ConnectionDecision::Rejected {
                code: "animation2d.connection_cycle".into(),
                message: "the connection would make the 2D pose graph cyclic".into(),
            };
        }
        ConnectionDecision::Allowed
    }
}

fn reaches(graph: &GraphDocument, start: NodeId, goal: NodeId) -> bool {
    let mut pending = vec![start];
    let mut visited = HashSet::new();
    while let Some(node) = pending.pop() {
        if node == goal {
            return true;
        }
        if visited.insert(node) {
            pending.extend(
                graph
                    .edges
                    .iter()
                    .filter(|edge| edge.from.node == node)
                    .map(|edge| edge.to.node),
            );
        }
    }
    false
}

fn settings() -> Vec<PropertyDescriptor> {
    vec![PropertyDescriptor {
        reference: descriptor(Keys::PROPERTY_SKELETON).expect("static setting"),
        display_name: "Skeleton".into(),
        value_type: descriptor(Keys::TYPE_SKELETON).expect("static type"),
        default_value: None,
        required: false,
        choices: Vec::new(),
        blank: Some(GraphValue::Asset(GraphAssetValue {
            asset: AssetId::NIL,
            expected: Some(descriptor(Keys::TYPE_SKELETON).expect("static type")),
        })),
        element: None,
        choice_source: None,
    }]
}

fn variable_types() -> Vec<VariableTypeDescriptor> {
    [
        (Keys::TYPE_FLOAT, "Float", Some(GraphValue::F64(0.0))),
        (Keys::TYPE_BOOL, "Bool", Some(GraphValue::Bool(false))),
        (Keys::TYPE_INT, "Int", Some(GraphValue::I64(0))),
        (Keys::TYPE_TRIGGER, "Trigger", None),
    ]
    .into_iter()
    .map(|(key, name, default_value)| VariableTypeDescriptor {
        data_type: descriptor(key).expect("static variable type"),
        display_name: name.into(),
        default_value,
    })
    .collect()
}

fn point_surfaces() -> Vec<GraphPointSurface> {
    let surface = |kind: &str, y_range: Option<&str>| GraphPointSurface {
        node_kind: descriptor(kind).expect("static node kind"),
        list: descriptor(Keys::PROPERTY_ENTRIES).expect("static property"),
        position: "position".into(),
        label: Some("clip".into()),
        x_range: descriptor(Keys::PROPERTY_RANGE_X).expect("static property"),
        y_range: y_range.map(|k| descriptor(k).expect("static property")),
    };
    vec![
        surface(Keys::NODE_BLEND_SPACE_1D, None),
        surface(Keys::NODE_BLEND_SPACE_2D, Some(Keys::PROPERTY_RANGE_Y)),
    ]
}

fn types() -> Vec<GraphTypeDescriptor> {
    [
        (Keys::TYPE_POSE, "Pose"),
        (Keys::TYPE_FLOAT, "Float"),
        (Keys::TYPE_BOOL, "Bool"),
        (Keys::TYPE_INT, "Int"),
        (Keys::TYPE_TRIGGER, "Trigger"),
        (Keys::TYPE_STRING, "String"),
        (Keys::TYPE_FLOAT_PARAMETER, "Float Parameter"),
        (Keys::TYPE_RANGE, "Range"),
        (Keys::TYPE_FLOAT_LIST, "Float List"),
        (Keys::TYPE_SKELETON, "Skeleton 2D"),
        (Keys::TYPE_CLIP, "Animation Clip 2D"),
        (Keys::TYPE_BLEND_ENTRY_1D, "Blend Entry 1D"),
        (Keys::TYPE_BLEND_ENTRY_2D, "Blend Entry 2D"),
        (Keys::TYPE_STATE, "State"),
        (Keys::TYPE_BLEND_ENTRY_1D_LIST, "Blend Entry 1D List"),
        (Keys::TYPE_BLEND_ENTRY_2D_LIST, "Blend Entry 2D List"),
        (Keys::TYPE_STATE_LIST, "State List"),
    ]
    .into_iter()
    .map(|(key, display_name)| GraphTypeDescriptor {
        reference: descriptor(key).expect("static type descriptor"),
        display_name: display_name.into(),
        color: None,
        variable_type: (key == Keys::TYPE_FLOAT_PARAMETER)
            .then(|| descriptor(Keys::TYPE_FLOAT).expect("static float type")),
    })
    .collect()
}

fn build_nodes() -> Vec<NodeKindDescriptor> {
    [
        (Keys::NODE_REST_POSE, "Rest Pose", "Sources"),
        (Keys::NODE_PLAY_CLIP, "Play Clip", "Sources"),
        (Keys::NODE_BLEND_SPACE_1D, "Blend Space 1D", "Sources"),
        (Keys::NODE_BLEND_SPACE_2D, "Blend Space 2D", "Sources"),
        (Keys::NODE_BLEND2, "Blend 2", "Blending"),
        (Keys::NODE_ADDITIVE, "Additive", "Blending"),
        (Keys::NODE_PLAYBACK_CHANNEL, "Playback Channel", "Flow"),
        (Keys::NODE_MONTAGE_SLOT, "Montage Slot", "Flow"),
        (Keys::NODE_OUTPUT, "Output", "Output"),
    ]
    .into_iter()
    .map(|(key, title, category)| NodeKindDescriptor {
        reference: descriptor(key).expect("static node descriptor"),
        version: acacia_graph::BUILTIN_NODE_KIND_VERSION,
        title: title.into(),
        category: category.into(),
        icon: None,
        search_terms: vec![title.to_lowercase()],
        documentation: None,
        ports: node_ports(key),
        properties: node_properties(key),
        capabilities: NodeCapabilities::SELECTABLE
            | NodeCapabilities::MOVABLE
            | NodeCapabilities::DELETABLE
            | NodeCapabilities::COPYABLE
            | NodeCapabilities::DUPLICABLE
            | NodeCapabilities::GROUPABLE,
        dynamic_ports: DynamicPortPolicy::None,
        semantic_parents: Vec::new(),
        view_key: None,
        instance_kind: None,
        ordered_children: false,
    })
    .collect()
}

fn node_ports(kind: &str) -> Vec<PortDescriptor> {
    let (inputs, output): (&[(&str, &str)], Option<&str>) = match kind {
        Keys::NODE_REST_POSE => (&[], Some(Keys::PORT_REST_POSE_POSE)),
        Keys::NODE_PLAY_CLIP => (&[], Some(Keys::PORT_PLAY_CLIP_POSE)),
        Keys::NODE_BLEND_SPACE_1D => (&[], Some(Keys::PORT_BLEND_SPACE_1D_POSE)),
        Keys::NODE_BLEND_SPACE_2D => (&[], Some(Keys::PORT_BLEND_SPACE_2D_POSE)),
        Keys::NODE_BLEND2 => (
            &[(Keys::PORT_BLEND2_A, "A"), (Keys::PORT_BLEND2_B, "B")],
            Some(Keys::PORT_BLEND2_POSE),
        ),
        Keys::NODE_ADDITIVE => (
            &[
                (Keys::PORT_ADDITIVE_BASE, "Base"),
                (Keys::PORT_ADDITIVE_ADDITIVE, "Additive"),
            ],
            Some(Keys::PORT_ADDITIVE_POSE),
        ),
        Keys::NODE_PLAYBACK_CHANNEL => (
            &[(Keys::PORT_PLAYBACK_CHANNEL_STATES_POSE, "States")],
            Some(Keys::PORT_PLAYBACK_CHANNEL_POSE),
        ),
        Keys::NODE_MONTAGE_SLOT => (
            &[(Keys::PORT_MONTAGE_SLOT_SOURCE, "Source")],
            Some(Keys::PORT_MONTAGE_SLOT_POSE),
        ),
        Keys::NODE_OUTPUT => (&[(Keys::PORT_OUTPUT_INPUT, "Pose")], None),
        _ => (&[], None),
    };
    let mut result: Vec<PortDescriptor> = inputs
        .iter()
        .enumerate()
        .map(|(order, (key, title))| {
            let multi = *key == Keys::PORT_PLAYBACK_CHANNEL_STATES_POSE;
            port_desc(key, title, PortDirection::Input, multi, order as i32)
        })
        .collect();
    if let Some(out_key) = output {
        result.push(port_desc(
            out_key,
            "Pose",
            PortDirection::Output,
            true,
            result.len() as i32,
        ));
    }
    result
}

fn port_desc(key: &str, title: &str, direction: PortDirection, multi: bool, order: i32) -> PortDescriptor {
    PortDescriptor {
        reference: descriptor(key).expect("static port descriptor"),
        display_name: title.into(),
        direction,
        data_type: descriptor(Keys::TYPE_POSE).expect("static pose type"),
        capacity: if multi {
            PortCapacity::Multi
        } else {
            PortCapacity::Single
        },
        flags: PortFlags::empty(),
        orientation: PortOrientation::Horizontal,
        order,
        default_value: None,
    }
}

fn node_properties(kind: &str) -> Vec<PropertyDescriptor> {
    match kind {
        Keys::NODE_PLAY_CLIP => vec![
            required_asset_prop(Keys::PROPERTY_CLIP, "Clip", Keys::TYPE_CLIP),
            string_prop(Keys::PROPERTY_LOOP_MODE, "Loop Mode", "Loop"),
            float_prop(Keys::PROPERTY_SPEED, "Speed", 1.0),
            optional_param_prop(Keys::PROPERTY_SPEED_PARAM, "Speed Parameter"),
        ],
        Keys::NODE_BLEND2 => vec![
            float_prop(Keys::PROPERTY_ALPHA, "Alpha", 0.5),
            optional_param_prop(Keys::PROPERTY_ALPHA_PARAM, "Alpha Parameter"),
            mask_prop(),
        ],
        Keys::NODE_ADDITIVE => vec![
            float_prop(Keys::PROPERTY_ALPHA, "Alpha", 1.0),
            optional_param_prop(Keys::PROPERTY_ALPHA_PARAM, "Alpha Parameter"),
            mask_prop(),
        ],
        Keys::NODE_BLEND_SPACE_1D => vec![
            required_param_prop(Keys::PROPERTY_PARAM, "Parameter"),
            range_prop(Keys::PROPERTY_RANGE_X, "Parameter Range"),
            list_prop(
                Keys::PROPERTY_ENTRIES,
                "Entries",
                Keys::TYPE_BLEND_ENTRY_1D_LIST,
                Keys::TYPE_BLEND_ENTRY_1D,
            ),
            string_prop(Keys::PROPERTY_SYNC_GROUP, "Sync Group", ""),
            bool_prop(Keys::PROPERTY_SYNC_MARKER_BASED, "Marker-Based Sync", false),
        ],
        Keys::NODE_BLEND_SPACE_2D => vec![
            required_param_prop(Keys::PROPERTY_PARAM_X, "X Parameter"),
            required_param_prop(Keys::PROPERTY_PARAM_Y, "Y Parameter"),
            range_prop(Keys::PROPERTY_RANGE_X, "X Range"),
            range_prop(Keys::PROPERTY_RANGE_Y, "Y Range"),
            list_prop(
                Keys::PROPERTY_ENTRIES,
                "Entries",
                Keys::TYPE_BLEND_ENTRY_2D_LIST,
                Keys::TYPE_BLEND_ENTRY_2D,
            ),
            string_prop(Keys::PROPERTY_SYNC_GROUP, "Sync Group", ""),
            bool_prop(Keys::PROPERTY_SYNC_MARKER_BASED, "Marker-Based Sync", false),
        ],
        Keys::NODE_PLAYBACK_CHANNEL => vec![list_prop(
            Keys::PROPERTY_STATES,
            "States",
            Keys::TYPE_STATE_LIST,
            Keys::TYPE_STATE,
        )],
        Keys::NODE_MONTAGE_SLOT => vec![required_string_prop(Keys::PROPERTY_SLOT_NAME, "Slot Name"), mask_prop()],
        _ => Vec::new(),
    }
}

fn required_asset_prop(key: &str, name: &str, value_type: &str) -> PropertyDescriptor {
    PropertyDescriptor {
        reference: descriptor(key).expect("static prop"),
        display_name: name.into(),
        value_type: descriptor(value_type).expect("static type"),
        default_value: None,
        required: true,
        choices: Vec::new(),
        blank: Some(GraphValue::Asset(GraphAssetValue {
            asset: AssetId::NIL,
            expected: Some(descriptor(value_type).expect("static type")),
        })),
        element: None,
        choice_source: None,
    }
}

fn required_param_prop(key: &str, name: &str) -> PropertyDescriptor {
    PropertyDescriptor {
        reference: descriptor(key).expect("static prop"),
        display_name: name.into(),
        value_type: descriptor(Keys::TYPE_FLOAT_PARAMETER).expect("static type"),
        default_value: None,
        required: true,
        choices: Vec::new(),
        blank: Some(GraphValue::Variable(VariableId::from_uuid(uuid::Uuid::nil()))),
        element: None,
        choice_source: None,
    }
}

fn optional_param_prop(key: &str, name: &str) -> PropertyDescriptor {
    PropertyDescriptor {
        reference: descriptor(key).expect("static prop"),
        display_name: name.into(),
        value_type: descriptor(Keys::TYPE_FLOAT_PARAMETER).expect("static type"),
        default_value: None,
        required: false,
        choices: Vec::new(),
        blank: Some(GraphValue::Variable(VariableId::from_uuid(uuid::Uuid::nil()))),
        element: None,
        choice_source: None,
    }
}

fn float_prop(key: &str, name: &str, default: f64) -> PropertyDescriptor {
    PropertyDescriptor {
        reference: descriptor(key).expect("static prop"),
        display_name: name.into(),
        value_type: descriptor(Keys::TYPE_FLOAT).expect("static type"),
        default_value: Some(GraphValue::F64(default)),
        required: false,
        choices: Vec::new(),
        blank: None,
        element: None,
        choice_source: None,
    }
}

fn bool_prop(key: &str, name: &str, default: bool) -> PropertyDescriptor {
    PropertyDescriptor {
        reference: descriptor(key).expect("static prop"),
        display_name: name.into(),
        value_type: descriptor(Keys::TYPE_BOOL).expect("static type"),
        default_value: Some(GraphValue::Bool(default)),
        required: false,
        choices: Vec::new(),
        blank: None,
        element: None,
        choice_source: None,
    }
}

fn string_prop(key: &str, name: &str, default: &str) -> PropertyDescriptor {
    PropertyDescriptor {
        reference: descriptor(key).expect("static prop"),
        display_name: name.into(),
        value_type: descriptor(Keys::TYPE_STRING).expect("static type"),
        default_value: Some(GraphValue::String(default.into())),
        required: false,
        choices: Vec::new(),
        blank: None,
        element: None,
        choice_source: None,
    }
}

fn required_string_prop(key: &str, name: &str) -> PropertyDescriptor {
    PropertyDescriptor {
        reference: descriptor(key).expect("static prop"),
        display_name: name.into(),
        value_type: descriptor(Keys::TYPE_STRING).expect("static type"),
        default_value: None,
        required: true,
        choices: Vec::new(),
        blank: Some(GraphValue::String(String::new())),
        element: None,
        choice_source: None,
    }
}

fn range_prop(key: &str, name: &str) -> PropertyDescriptor {
    PropertyDescriptor {
        reference: descriptor(key).expect("static prop"),
        display_name: name.into(),
        value_type: descriptor(Keys::TYPE_RANGE).expect("static type"),
        default_value: Some(GraphValue::Vec2([Keys::RANGE_DEFAULT[0], Keys::RANGE_DEFAULT[1]])),
        required: false,
        choices: Vec::new(),
        blank: None,
        element: None,
        choice_source: None,
    }
}

fn mask_prop() -> PropertyDescriptor {
    list_prop(
        Keys::PROPERTY_MASK_WEIGHTS,
        "Bone Mask Weights",
        Keys::TYPE_FLOAT_LIST,
        Keys::TYPE_FLOAT,
    )
}

fn list_prop(key: &str, name: &str, list_type: &str, elem_type: &str) -> PropertyDescriptor {
    PropertyDescriptor {
        reference: descriptor(key).expect("static prop"),
        display_name: name.into(),
        value_type: descriptor(list_type).expect("static type"),
        default_value: Some(GraphValue::List(GraphListValue {
            element_type: descriptor(elem_type).expect("static elem type"),
            values: Vec::new(),
        })),
        required: false,
        choices: Vec::new(),
        blank: None,
        element: default_element_value(elem_type),
        choice_source: None,
    }
}

fn default_element_value(elem_type: &str) -> Option<GraphValue> {
    match elem_type {
        Keys::TYPE_FLOAT => Some(GraphValue::F64(1.0)),
        Keys::TYPE_BLEND_ENTRY_1D => {
            let mut map = BTreeMap::new();
            map.insert("position".into(), GraphValue::F64(0.0));
            map.insert(
                "clip".into(),
                GraphValue::Asset(GraphAssetValue {
                    asset: AssetId::NIL,
                    expected: Some(descriptor(Keys::TYPE_CLIP).expect("static clip")),
                }),
            );
            Some(GraphValue::Map(GraphMapValue {
                value_type: descriptor(Keys::TYPE_BLEND_ENTRY_1D).expect("static elem"),
                values: map,
            }))
        }
        Keys::TYPE_BLEND_ENTRY_2D => {
            let mut map = BTreeMap::new();
            map.insert("position".into(), GraphValue::Vec2([0.0, 0.0]));
            map.insert(
                "clip".into(),
                GraphValue::Asset(GraphAssetValue {
                    asset: AssetId::NIL,
                    expected: Some(descriptor(Keys::TYPE_CLIP).expect("static clip")),
                }),
            );
            Some(GraphValue::Map(GraphMapValue {
                value_type: descriptor(Keys::TYPE_BLEND_ENTRY_2D).expect("static elem"),
                values: map,
            }))
        }
        Keys::TYPE_STATE => {
            let mut map = BTreeMap::new();
            map.insert("name".into(), GraphValue::String("State".into()));
            Some(GraphValue::Map(GraphMapValue {
                value_type: descriptor(Keys::TYPE_STATE).expect("static elem"),
                values: map,
            }))
        }
        _ => None,
    }
}

fn rest_pose_template() -> GraphTemplate {
    let mut document = GraphDocument::new(
        GraphId::new(),
        animation_graph_2d_domain(),
        ANIMATION_GRAPH_2D_DOMAIN_VERSION,
    );
    let rest_pose = instantiate(Keys::NODE_REST_POSE, [0.0, 0.0]);
    let output = instantiate(Keys::NODE_OUTPUT, [320.0, 0.0]);
    document.edges.push(GraphEdge {
        id: EdgeId::new(),
        kind: descriptor(Keys::EDGE_POSE).expect("static pose edge"),
        from: GraphEndpoint {
            node: rest_pose.id,
            port: first_port(&rest_pose, PortDirection::Output),
        },
        to: GraphEndpoint {
            node: output.id,
            port: first_port(&output, PortDirection::Input),
        },
        order: None,
        properties: PropertyMap::new(),
        extensions: OpaqueTable::new(),
    });
    document.nodes = vec![rest_pose, output];
    GraphTemplate {
        reference: descriptor(Keys::TEMPLATE_REST_POSE).expect("static template"),
        display_name: "Animation Graph 2D".into(),
        document,
        name_setting: None,
    }
}

fn instantiate(kind: &str, position: [f32; 2]) -> GraphNode {
    NODE_KINDS_2D
        .iter()
        .find(|n| n.reference.key.as_str() == kind)
        .expect("catalogued 2D animation node kind")
        .instantiate(position, None)
        .expect("top-level 2D animation node kind")
}

fn first_port(node: &GraphNode, direction: PortDirection) -> Option<acacia_graph::PortId> {
    node.ports.iter().find(|p| p.direction == direction).map(|p| p.id)
}
