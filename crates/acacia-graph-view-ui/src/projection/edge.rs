use super::{NODE_HEADER_HEIGHT, PORT_ROW_HEIGHT, ProjectedRecord, screen_point, style};
use acacia_graph_view::{
    GraphView, GraphViewEdge, GraphViewElementId, GraphViewEndpoint, GraphViewPortDirection,
    GraphViewState,
};

pub(crate) fn record(
    asset: &GraphView,
    state: &GraphViewState,
    edge: &GraphViewEdge,
) -> Option<ProjectedRecord> {
    let from = endpoint_anchor(asset, edge.from(), true, state)?;
    let to = endpoint_anchor(asset, edge.to(), false, state)?;
    let id = GraphViewElementId::Edge(edge.id());
    let mut record = ProjectedRecord::new(state, id);
    let thickness = if state.selection().any(|selected| selected == id) {
        3.0
    } else {
        2.0
    };
    let middle = (from[0] + to[0]) * 0.5;
    record.styles.extend(style::rect(
        "wire-a",
        [
            from[0].min(middle),
            from[1],
            (from[0] - middle).abs().max(2.0),
            thickness,
        ],
    ));
    record.styles.extend(style::rect(
        "wire-b",
        [
            middle,
            from[1].min(to[1]),
            thickness,
            (from[1] - to[1]).abs().max(2.0),
        ],
    ));
    record.styles.extend(style::rect(
        "wire-c",
        [
            middle.min(to[0]),
            to[1],
            (middle - to[0]).abs().max(2.0),
            thickness,
        ],
    ));
    let color = state.telemetry(id).and_then(|value| value.accent_color());
    for local in ["wire-a", "wire-b", "wire-c"] {
        record
            .styles
            .push(style::color(local, "background-color", color));
    }
    Some(record)
}

fn endpoint_anchor(
    asset: &GraphView,
    endpoint: GraphViewEndpoint,
    is_from: bool,
    state: &GraphViewState,
) -> Option<[f32; 2]> {
    let node = asset.node(endpoint.node())?;
    let direction = endpoint
        .port()
        .and_then(|id| node.port(id))
        .map(|port| port.direction());
    let on_right = direction
        .map(|direction| direction == GraphViewPortDirection::Output)
        .unwrap_or(is_from);
    let row = endpoint
        .port()
        .and_then(|id| node.ports().iter().position(|port| port.id() == id));
    let x = node.position()[0] + if on_right { node.size()[0] } else { 0.0 };
    let y = node.position()[1]
        + row
            .map(|row| NODE_HEADER_HEIGHT + (row as f32 + 0.5) * PORT_ROW_HEIGHT)
            .unwrap_or(node.size()[1] * 0.5);
    Some(screen_point([x, y], state))
}
