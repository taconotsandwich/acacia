//! What the schema declares for an editor beyond its node kinds: the starting
//! document, the document settings, the variable types and the blend surfaces.

use acacia_core::AssetId;
use acacia_graph::{
    EdgeId, GraphAssetValue, GraphDocument, GraphEdge, GraphEndpoint, GraphId, GraphNode,
    GraphPointSurface, GraphTemplate, GraphValue, OpaqueTable, PortDirection, PropertyDescriptor,
    PropertyMap, VariableTypeDescriptor, descriptor,
};

use super::super::keys::{
    ANIMATION_GRAPH_DOMAIN_VERSION, AnimationGraphDescriptorKeys as Keys, animation_graph_domain,
};
use super::node_kind;

/// A rest pose wired to the output. It names no skeleton, because a template
/// cannot name an asset, so a new graph compiles with the warning that asks
/// the author for one.
pub(super) fn rest_pose_template() -> GraphTemplate {
    let mut document = GraphDocument::new(
        GraphId::new(),
        animation_graph_domain(),
        ANIMATION_GRAPH_DOMAIN_VERSION,
    );
    let rest_pose = instantiate(Keys::NODE_REST_POSE, [0.0, 0.0]);
    let output = instantiate(Keys::NODE_OUTPUT, [320.0, 0.0]);
    document.edges.push(GraphEdge {
        id: EdgeId::new(),
        kind: descriptor(Keys::EDGE_POSE).expect("static pose edge descriptor"),
        from: GraphEndpoint {
            node: rest_pose.id,
            port: port(&rest_pose, PortDirection::Output),
        },
        to: GraphEndpoint {
            node: output.id,
            port: port(&output, PortDirection::Input),
        },
        order: None,
        properties: PropertyMap::new(),
        extensions: OpaqueTable::new(),
    });
    document.nodes = vec![rest_pose, output];
    GraphTemplate {
        reference: descriptor(Keys::TEMPLATE_REST_POSE).expect("static animation template"),
        display_name: "Animation Graph".into(),
        document,
        name_setting: None,
    }
}

fn instantiate(kind: &str, position: [f32; 2]) -> GraphNode {
    node_kind(kind)
        .expect("catalogued animation node kind")
        .instantiate(position, None)
        .expect("top-level animation node kind")
}

fn port(node: &GraphNode, direction: PortDirection) -> Option<acacia_graph::PortId> {
    node.ports
        .iter()
        .find(|port| port.direction == direction)
        .map(|port| port.id)
}

pub(super) fn settings() -> Vec<PropertyDescriptor> {
    vec![PropertyDescriptor {
        reference: descriptor(Keys::PROPERTY_SKELETON).expect("static animation setting"),
        display_name: "Skeleton".into(),
        value_type: descriptor(Keys::TYPE_SKELETON).expect("static animation setting type"),
        default_value: None,
        required: false,
        choices: Vec::new(),
        blank: Some(GraphValue::Asset(GraphAssetValue {
            asset: AssetId::NIL,
            expected: Some(descriptor(Keys::TYPE_SKELETON).expect("static skeleton type")),
        })),
        element: None,
        choice_source: None,
    }]
}

pub(super) fn variable_types() -> Vec<VariableTypeDescriptor> {
    [
        (Keys::TYPE_FLOAT, "Float", Some(GraphValue::F64(0.0))),
        (Keys::TYPE_BOOL, "Bool", Some(GraphValue::Bool(false))),
        (Keys::TYPE_INT, "Int", Some(GraphValue::I64(0))),
        (Keys::TYPE_TRIGGER, "Trigger", None),
        (
            Keys::TYPE_VEC3,
            "Vector3",
            Some(GraphValue::Vec3([0.0, 0.0, 0.0])),
        ),
    ]
    .into_iter()
    .map(|(key, name, default_value)| VariableTypeDescriptor {
        data_type: descriptor(key).expect("static animation variable type"),
        display_name: name.into(),
        default_value,
    })
    .collect()
}

pub(super) fn point_surfaces() -> Vec<GraphPointSurface> {
    let surface = |kind: &str, y_range: Option<&str>| GraphPointSurface {
        node_kind: descriptor(kind).expect("static animation node kind"),
        list: descriptor(Keys::PROPERTY_ENTRIES).expect("static animation property"),
        position: "position".into(),
        label: Some("clip".into()),
        x_range: descriptor(Keys::PROPERTY_RANGE_X).expect("static animation property"),
        y_range: y_range.map(|key| descriptor(key).expect("static animation property")),
    };
    vec![
        surface(Keys::NODE_BLEND_SPACE_1D, None),
        surface(Keys::NODE_BLEND_SPACE_2D, Some(Keys::PROPERTY_RANGE_Y)),
    ]
}
