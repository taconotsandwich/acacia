use super::{NODE_HEADER_HEIGHT, PORT_METRICS, PORT_ROW_HEIGHT, ProjectedRecord, screen_position_size, style};
use acacia_core::PortDirection;
use acacia_graph_view::{GraphViewElementId, GraphViewNode, GraphViewState, GraphViewTelemetry};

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
    style::rect(&mut record, bounds);
    record.number("header_h", style::finite(NODE_HEADER_HEIGHT * state.zoom()));
    record.number("port_top", 0.0);
    record.number("port_h", style::finite(PORT_ROW_HEIGHT * state.zoom()));
    let mut records = vec![record];
    for (row, port) in node.ports().iter().enumerate() {
        let id = GraphViewElementId::Port(port.id());
        let mut record = ProjectedRecord::new(state, id);
        record.boolean("node_visible", false);
        record.boolean("port_visible", true);
        record.text("label", port.descriptor().label());
        record.text("category", "");
        record.text("body", "");
        let direction = if port.direction() == PortDirection::Output {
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
        style::rect(&mut record, bounds);
        record.number("header_h", style::finite(NODE_HEADER_HEIGHT * state.zoom()));
        record.number(
            "port_top",
            style::finite(PORT_METRICS.port_band_top(row) * state.zoom()),
        );
        record.number("port_h", style::finite(PORT_ROW_HEIGHT * state.zoom()));
        records.push(record);
    }
    records
}
