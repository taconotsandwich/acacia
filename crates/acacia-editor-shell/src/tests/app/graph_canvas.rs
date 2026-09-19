#[test]
fn graph_node_subtrees_render_their_own_ports_and_property_rows() {
    let panel = include_str!("../../../ui/panels/graph.slint");

    // The main-canvas node subtree spans from the node repeater to the alignment
    // guides that follow it (the minimap's own node repeater sits after the guides,
    // so this window excludes it).
    let node_start = panel
        .find("for node in GraphContract.graph-node-rows: Rectangle {")
        .expect("the node repeater must be present");
    let node_end = panel[node_start..]
        .find("// Alignment guides")
        .map(|offset| node_start + offset)
        .expect("the alignment guides must follow the node subtree");
    let node_block = &panel[node_start..node_end];

    // Ports render inside the node subtree, one iteration per row of THIS node's
    // slice, indexed off node.port-start and placed node-relatively so they follow
    // the body.
    assert!(
        node_block.contains("for i in node.port-count: port-cell := Rectangle {"),
        "each node subtree must render its own ports by count"
    );
    assert!(
        node_block.contains("GraphContract.graph-port-rows[node.port-start + i]"),
        "the port cell must index this node's contiguous graph-port-rows slice"
    );
    assert!(
        node_block.contains("(port.x - node.x)") && node_block.contains("(port.y - node.y)"),
        "ports must be positioned node-relatively so they follow the body live"
    );

    // Property rows render inside the same subtree, indexed off node.prop-start and
    // placed node-relatively.
    assert!(
        node_block.contains("for i in node.prop-count: prop-row := Rectangle {"),
        "each node subtree must render its own property rows by count"
    );
    assert!(
        node_block.contains("GraphContract.graph-property-rows[node.prop-start + i]"),
        "the property row must index this node's contiguous graph-property-rows slice"
    );
    assert!(
        node_block.contains("(prop.x - node.x)") && node_block.contains("(prop.y - node.y)"),
        "property rows must be positioned node-relatively so they follow the body live"
    );

    // Ports are declared before the property rows so the controls paint above both
    // the ports and the full-node drag handle (declaration order == paint order).
    let port_loop = node_block
        .find("for i in node.port-count:")
        .expect("the port loop must be in the node subtree");
    let prop_loop = node_block
        .find("for i in node.prop-count:")
        .expect("the property loop must be in the node subtree");
    assert!(
        port_loop < prop_loop,
        "ports must be declared before the property rows in the node subtree"
    );

    // The restructure retires commit 52a90eee's per-row drag-follow machinery:
    // node-relative children ride the body's snapped position structurally.
    assert!(
        !panel.contains("drag-delta-sx") && !panel.contains("drag-delta-sy"),
        "the per-row drag-follow delta must be gone (children follow the body structurally)"
    );
    assert!(
        !panel.contains("drag-start-sx") && !panel.contains("drag-start-sy"),
        "the drag-start stamps that seeded the delta must be gone"
    );
}

#[test]
fn graph_hit_test_handler_publishes_hover_without_committing() {
    let actions = include_str!("../../app/graph_actions.rs");
    let start = actions
        .find("graph.on_graph_hit_test")
        .expect("graph-hit-test handler must be wired");
    // Bound the scan to this handler: end at the next callback wiring (or EOF).
    let rest = &actions[start + "graph.on_graph_hit_test".len()..];
    let end = rest
        .find("graph.on_graph_set_viewport")
        .unwrap_or(rest.len());
    let body = &rest[..end];

    assert!(
        !body.contains("run_command"),
        "graph-hit-test must not commit a command or trigger a reprojection"
    );

    assert!(
        body.contains("set_graph_hover_kind") && body.contains("set_graph_hover_id"),
        "graph-hit-test must publish the transient hover kind/id"
    );
    assert!(
        body.contains("set_graph_hovered_wire_id"),
        "graph-hit-test must drive the hovered wire id from the edge hit"
    );
}
