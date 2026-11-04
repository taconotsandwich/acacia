//! A graph as an author leaves it: two states of one channel, each playing a clip. The editor's
//! session tests and the host's inspector tests import the same one.

use acacia_animation3d::graph::authoring::{
    ANIMATION_GRAPH_DOMAIN_VERSION, AnimationGraphDescriptorKeys as Keys, animation_graph_domain,
};
use acacia_core::AssetId;
use acacia_graph::{
    DescriptorKey, DescriptorRef, EdgeId, GraphAssetValue, GraphDocument, GraphEdge, GraphEndpoint,
    GraphId, GraphListValue, GraphMapValue, GraphNode, GraphPort, GraphValue, NodeId, OpaqueTable,
    PortCapacity, PortDirection, PortId, PropertyMap, descriptor,
};

pub(super) fn key(value: &str) -> DescriptorKey {
    DescriptorKey::new(value).unwrap()
}

fn reference(value: &str) -> DescriptorRef {
    descriptor(value).unwrap()
}

pub(super) fn asset_value(asset: AssetId) -> GraphValue {
    GraphValue::Asset(GraphAssetValue {
        asset,
        expected: None,
    })
}

pub(super) struct Authored {
    pub(super) graph: GraphDocument,
    pub(super) jump: NodeId,
}

fn port(
    definition: &str,
    direction: PortDirection,
    capacity: PortCapacity,
    order: i32,
) -> GraphPort {
    GraphPort {
        id: PortId::new(),
        definition: reference(definition),
        direction,
        data_type: reference(Keys::TYPE_POSE),
        capacity,
        default_value: None,
        order,
        extensions: OpaqueTable::new(),
    }
}

fn node(kind: &str, ports: Vec<GraphPort>, properties: PropertyMap) -> GraphNode {
    GraphNode {
        id: NodeId::new(),
        kind: reference(kind),
        kind_version: 1,
        position: [0.0, 0.0],
        authored_size: None,
        parent: None,
        order: None,
        properties,
        ports,
        extensions: OpaqueTable::new(),
    }
}

fn play_clip(clip: AssetId) -> GraphNode {
    let mut properties = PropertyMap::new();
    properties.insert(key(Keys::PROPERTY_CLIP), asset_value(clip));
    node(
        Keys::NODE_PLAY_CLIP,
        vec![port(
            Keys::PORT_PLAY_CLIP_POSE,
            PortDirection::Output,
            PortCapacity::Multi,
            0,
        )],
        properties,
    )
}

fn state(name: &str) -> GraphValue {
    GraphValue::Map(GraphMapValue {
        value_type: reference(Keys::TYPE_POSE),
        values: [
            ("name".to_owned(), GraphValue::String(name.to_owned())),
            (
                "tags".to_owned(),
                GraphValue::List(GraphListValue {
                    element_type: reference(Keys::TYPE_POSE),
                    values: Vec::new(),
                }),
            ),
        ]
        .into_iter()
        .collect(),
    })
}

fn edge(from: &GraphNode, to: &GraphNode, order: Option<i32>) -> GraphEdge {
    let output = from
        .ports
        .iter()
        .find(|port| port.direction == PortDirection::Output);
    let input = to
        .ports
        .iter()
        .find(|port| port.direction == PortDirection::Input);
    GraphEdge {
        id: EdgeId::new(),
        kind: reference(Keys::EDGE_POSE),
        from: GraphEndpoint {
            node: from.id,
            port: output.map(|port| port.id),
        },
        to: GraphEndpoint {
            node: to.id,
            port: input.map(|port| port.id),
        },
        order,
        properties: PropertyMap::new(),
        extensions: OpaqueTable::new(),
    }
}

/// Idle and Jump, each a state of the one channel the output shows.
pub(super) fn authored_graph(skeleton: AssetId, idle: AssetId, jump: AssetId) -> Authored {
    let mut graph = GraphDocument::new(
        GraphId::new(),
        animation_graph_domain(),
        ANIMATION_GRAPH_DOMAIN_VERSION,
    );
    graph
        .settings
        .insert(key(Keys::PROPERTY_SKELETON), asset_value(skeleton));
    let idle = play_clip(idle);
    let jump = play_clip(jump);
    let mut states = PropertyMap::new();
    states.insert(
        key(Keys::PROPERTY_STATES),
        GraphValue::List(GraphListValue {
            element_type: reference(Keys::TYPE_POSE),
            values: vec![state("Idle"), state("Jump")],
        }),
    );
    let channel = node(
        Keys::NODE_PLAYBACK_CHANNEL,
        vec![
            port(
                Keys::PORT_PLAYBACK_CHANNEL_STATES_POSE,
                PortDirection::Input,
                PortCapacity::Multi,
                0,
            ),
            port(
                Keys::PORT_PLAYBACK_CHANNEL_POSE,
                PortDirection::Output,
                PortCapacity::Multi,
                1,
            ),
        ],
        states,
    );
    let output = node(
        Keys::NODE_OUTPUT,
        vec![port(
            Keys::PORT_OUTPUT_INPUT,
            PortDirection::Input,
            PortCapacity::Single,
            0,
        )],
        PropertyMap::new(),
    );
    graph.edges = vec![
        edge(&idle, &channel, Some(0)),
        edge(&jump, &channel, Some(1)),
        edge(&channel, &output, None),
    ];
    let jump_id = jump.id;
    graph.nodes = vec![idle, jump, channel, output];
    Authored {
        graph,
        jump: jump_id,
    }
}
