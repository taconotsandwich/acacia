use super::{screen_position_size, style, ProjectedRecord, NODE_HEADER_HEIGHT, PORT_ROW_HEIGHT};
use acacia_graph_view::{
    GraphViewElementId, GraphViewNode, GraphViewPortDirection, GraphViewState, GraphViewTelemetry,
};

pub(crate) fn records(state: &GraphViewState, node: &GraphViewNode) -> Vec<ProjectedRecord> {
    let bounds = screen_position_size(node.position(), node.size(), state);
    let mut record = ProjectedRecord::new(state, GraphViewElementId::Node(node.id()));
    record.boolean("node_visible", true);
    record.boolean("port_visible", false);
    record.text("label", node.descriptor().label());
    record.text("category", node.category());
    record.text("body", node.summary().unwrap_or_default());
    record.text("preview", "");
    record.text("port_classes", "");
    record.styles.extend(style::rect("item", bounds));
    record.styles.extend(style::border(
        "node",
        state
            .telemetry(GraphViewElementId::Node(node.id()))
            .and_then(|value| value.accent_color()),
    ));
    record.styles.push(style::length(
        "header",
        "height",
        NODE_HEADER_HEIGHT * state.zoom(),
    ));
    let mut records = vec![record];
    for (row, port) in node.ports().iter().enumerate() {
        let id = GraphViewElementId::Port(port.id());
        let mut record = ProjectedRecord::new(state, id);
        record.boolean("node_visible", false);
        record.boolean("port_visible", true);
        record.text("label", port.descriptor().label());
        record.text("category", "");
        record.text("body", "");
        let direction = if port.direction() == GraphViewPortDirection::Output {
            "graph-port-output"
        } else {
            "graph-port-input"
        };
        record.text("port_classes", direction);
        record.text(
            "preview",
            state
                .telemetry(id)
                .and_then(GraphViewTelemetry::value_preview)
                .or_else(|| port.value_preview())
                .unwrap_or_default(),
        );
        record.styles.extend(style::rect("item", bounds));
        record.styles.push(style::length(
            "port",
            "top",
            (NODE_HEADER_HEIGHT + row as f32 * PORT_ROW_HEIGHT) * state.zoom(),
        ));
        record.styles.push(style::length(
            "port",
            "height",
            PORT_ROW_HEIGHT * state.zoom(),
        ));
        record.styles.extend(style::border(
            "port",
            state.telemetry(id).and_then(|value| value.accent_color()),
        ));
        records.push(record);
    }
    records
}
