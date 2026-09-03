//! One graph edge, drawn as the three axis-aligned segments that join its two
//! endpoint anchors.

use acacia_graph_view::{
    GraphView, GraphViewEdge, GraphViewElementId, GraphViewEndpoint, GraphViewPortDirection,
    GraphViewState,
};
use acacia_ui::DomTree;
use acacia_ui_style::{Color, CssProperty, Declaration};

use crate::projection::telemetry::{presentation, push_telemetry};
use crate::projection::{
    author_attribute, screen_point, style, NODE_HEADER_HEIGHT, PORT_ROW_HEIGHT,
};

/// The thinnest a wire segment is drawn, so a zero-length run stays visible.
const MIN_SEGMENT: f32 = 2.0;

pub(crate) fn push_edge(
    dom: &mut DomTree,
    board: u32,
    asset: &GraphView,
    state: &GraphViewState,
    edge: &GraphViewEdge,
) {
    let Some(from) = endpoint_anchor(asset, edge.from(), true, state) else {
        return;
    };
    let Some(to) = endpoint_anchor(asset, edge.to(), false, state) else {
        return;
    };
    let id = GraphViewElementId::Edge(edge.id());
    let edge_presentation = presentation(state, id);
    let accent = edge_presentation.accent_color;

    let index = dom.add_node(board, "div");
    {
        let node = dom.node_mut(index);
        node.id = Some(format!("graph-edge-{}", edge.id()));
        node.classes.push("graph-edge".to_owned());
        node.classes.extend(edge_presentation.classes);
        author_attribute(node, "data-graph-element-kind", "edge");
        author_attribute(node, "data-graph-element-id", &edge.id().to_string());
        author_attribute(
            node,
            "aria-label",
            &format!("Edge: {}", edge.descriptor().label()),
        );
        node.inline_style = edge_presentation.accent;
    }

    let middle_x = (from[0] + to[0]) * 0.5;
    push_segment(
        dom,
        index,
        "horizontal",
        horizontal(from[0], middle_x, from[1]),
        accent,
    );
    push_segment(
        dom,
        index,
        "vertical",
        vertical(middle_x, from[1], to[1]),
        accent,
    );
    push_segment(
        dom,
        index,
        "horizontal",
        horizontal(middle_x, to[0], to[1]),
        accent,
    );
    push_telemetry(dom, index, state.telemetry(id));
}

/// The wire run between two anchors on one axis, as the declarations the
/// segment carries. A run shorter than `MIN_SEGMENT` still draws.
fn push_segment(
    dom: &mut DomTree,
    parent: u32,
    axis: &str,
    mut declarations: Vec<Declaration>,
    accent: Option<Color>,
) {
    if let Some(color) = accent {
        declarations.push(style::declaration(CssProperty::BackgroundColor(color)));
    }
    let index = dom.add_node(parent, "i");
    let node = dom.node_mut(index);
    node.classes.push("graph-wire-segment".to_owned());
    node.classes.push(axis.to_owned());
    node.inline_style = declarations;
}

fn horizontal(from_x: f32, to_x: f32, y: f32) -> Vec<Declaration> {
    vec![
        style::declaration(CssProperty::Left(style::px(from_x.min(to_x)))),
        style::declaration(CssProperty::Top(style::px(y))),
        style::declaration(CssProperty::Width(style::px(
            (to_x - from_x).abs().max(MIN_SEGMENT),
        ))),
    ]
}

fn vertical(x: f32, from_y: f32, to_y: f32) -> Vec<Declaration> {
    vec![
        style::declaration(CssProperty::Left(style::px(x))),
        style::declaration(CssProperty::Top(style::px(from_y.min(to_y)))),
        style::declaration(CssProperty::Height(style::px(
            (to_y - from_y).abs().max(MIN_SEGMENT),
        ))),
    ]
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
        .and_then(|port_id| node.port(port_id))
        .map(|port| port.direction());
    let on_right = direction
        .map(|direction| direction == GraphViewPortDirection::Output)
        .unwrap_or(is_from);
    let row = endpoint
        .port()
        .and_then(|port_id| node.ports().iter().position(|port| port.id() == port_id));
    let x = node.position()[0] + if on_right { node.size()[0] } else { 0.0 };
    let y = node.position()[1]
        + row
            .map(|row| NODE_HEADER_HEIGHT + (row as f32 + 0.5) * PORT_ROW_HEIGHT)
            .unwrap_or(node.size()[1] * 0.5);
    Some(screen_point([x, y], state))
}
