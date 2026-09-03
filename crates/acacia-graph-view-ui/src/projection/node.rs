//! One graph node: its header, its optional summary, and one row per port.

use acacia_graph_view::{
    GraphViewElementId, GraphViewNode, GraphViewPortDirection, GraphViewState, GraphViewTelemetry,
};
use acacia_ui::DomTree;
use acacia_ui_style::CssProperty;

use crate::projection::telemetry::{presentation, push_telemetry};
use crate::projection::{
    author_attribute, screen_position_size, style, NODE_HEADER_HEIGHT, PORT_ROW_HEIGHT,
};

pub(crate) fn push_node(
    dom: &mut DomTree,
    board: u32,
    state: &GraphViewState,
    graph_node: &GraphViewNode,
) {
    let id = GraphViewElementId::Node(graph_node.id());
    let node_presentation = presentation(state, id);
    let index = dom.add_node(board, "article");
    {
        let node = dom.node_mut(index);
        node.id = Some(format!("graph-node-{}", graph_node.id()));
        node.classes.push("graph-node".to_owned());
        node.classes.extend(node_presentation.classes);
        author_attribute(node, "data-graph-element-kind", "node");
        author_attribute(node, "data-graph-element-id", &graph_node.id().to_string());
        author_attribute(node, "data-node-kind", graph_node.descriptor().key());
        author_attribute(
            node,
            "aria-label",
            &format!("Node: {}", graph_node.descriptor().label()),
        );
        node.inline_style = style::box_rect(screen_position_size(
            graph_node.position(),
            graph_node.size(),
            state,
        ));
        node.inline_style.extend(node_presentation.accent);
    }

    let header = dom.add_node(index, "header");
    {
        let node = dom.node_mut(header);
        node.classes.push("graph-node-header".to_owned());
        node.inline_style = vec![style::declaration(CssProperty::Height(style::px(
            NODE_HEADER_HEIGHT * state.zoom(),
        )))];
    }
    let label = dom.add_node(header, "strong");
    dom.add_text(label, graph_node.descriptor().label());
    let category = dom.add_node(header, "small");
    dom.add_text(category, graph_node.category());

    if let Some(summary) = graph_node.summary() {
        let paragraph = dom.add_node(index, "p");
        dom.node_mut(paragraph)
            .classes
            .push("graph-node-summary".to_owned());
        dom.add_text(paragraph, summary);
    }

    for (row, port) in graph_node.ports().iter().enumerate() {
        push_port(dom, index, state, port, row);
    }
    push_telemetry(dom, index, state.telemetry(id));
}

fn push_port(
    dom: &mut DomTree,
    parent: u32,
    state: &GraphViewState,
    port: &acacia_graph_view::GraphViewPort,
    row: usize,
) {
    let zoom = state.zoom();
    let id = GraphViewElementId::Port(port.id());
    let port_presentation = presentation(state, id);
    let direction = match port.direction() {
        GraphViewPortDirection::Input => "input",
        GraphViewPortDirection::Output => "output",
    };
    let preview = state
        .telemetry(id)
        .and_then(GraphViewTelemetry::value_preview)
        .or_else(|| port.value_preview());

    let index = dom.add_node(parent, "button");
    {
        let node = dom.node_mut(index);
        node.id = Some(format!("graph-port-{}", port.id()));
        node.classes.push("graph-port".to_owned());
        node.classes.push(format!("graph-port-{direction}"));
        node.classes.extend(port_presentation.classes);
        author_attribute(node, "type", "button");
        author_attribute(node, "data-graph-element-kind", "port");
        author_attribute(node, "data-graph-element-id", &port.id().to_string());
        author_attribute(node, "data-port-direction", direction);
        author_attribute(
            node,
            "aria-label",
            &format!("{direction} port: {}", port.descriptor().label()),
        );
        node.inline_style = vec![
            style::declaration(CssProperty::Top(style::px(
                (NODE_HEADER_HEIGHT + row as f32 * PORT_ROW_HEIGHT) * zoom,
            ))),
            style::declaration(CssProperty::Height(style::px(PORT_ROW_HEIGHT * zoom))),
        ];
        node.inline_style.extend(port_presentation.accent);
    }

    let dot = dom.add_node(index, "i");
    dom.node_mut(dot).classes.push("graph-port-dot".to_owned());
    let label = dom.add_node(index, "span");
    dom.add_text(label, port.descriptor().label());
    if let Some(preview) = preview {
        let value = dom.add_node(index, "small");
        dom.add_text(value, preview);
    }
}
