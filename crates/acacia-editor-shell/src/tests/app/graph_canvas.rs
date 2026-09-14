#[test]
fn flat_slider_commits_edited_only_on_release_and_inline_commit() {
    let widgets_src = include_str!("../../../ui/widgets.slint");
    let start = widgets_src
        .find("export component FlatSlider")
        .expect("FlatSlider must exist in widgets.slint");
    // FlatSlider is the last component in the file, so the region runs to the end.
    let region = &widgets_src[start..];

    // The slider's value math is driven through the Rust-backed ControlLogic global
    // rather than a local Slint helper: the pointer map routes through
    // value-from-pointer, and the retired px-to-value function is gone from the file
    // entirely (no local re-derivation of the knob-inset map).
    assert!(
        widgets_src.contains("ControlLogic.value-from-pointer"),
        "FlatSlider must map the pointer through ControlLogic.value-from-pointer"
    );
    assert!(
        !widgets_src.contains("px-to-value"),
        "the local px-to-value helper must be gone -- the math lives in ControlLogic"
    );

    // edited() is invoked exactly three times: the pointer-release commit, the
    // inline field's `accepted` (Enter / click-away) commit, and the keyboard
    // `step` nudge. Each is a discrete single commit; any additional occurrence
    // means a mid-gesture commit crept in.
    assert_eq!(
        region.matches("root.edited(").count(),
        3,
        "FlatSlider must call edited() exactly three times: the release commit, the \
         inline-field commit, and the keyboard step"
    );

    // Keyboard stepping routes through the shared Rust step map and commits through
    // the SAME edited() path as a drag release. The `step` function (declared before
    // the groove) resolves the nudge via ControlLogic.step-value and commits it.
    let step_start = region
        .find("function step(op: int) {")
        .expect("FlatSlider must expose a keyboard `step` function");
    let step_end = region[step_start..]
        .find("// Groove:")
        .map(|offset| step_start + offset)
        .expect("the groove must follow the step function");
    let step_fn = &region[step_start..step_end];
    assert!(
        step_fn.contains("ControlLogic.step-value(root.value, root.minimum, root.maximum, op)"),
        "the step function must resolve the nudge through ControlLogic.step-value"
    );
    assert!(
        step_fn.contains("root.edited("),
        "each keyboard step must commit through the same edited() path as a release"
    );

    // The keys live in a FocusScope handler that maps arrows/page/home/end to step
    // ops and rejects everything else so the editor's global shortcuts stay live.
    let key_start = region
        .find("key-pressed(event) => {")
        .expect("FlatSlider must handle keys in a FocusScope");
    let key_end = region[key_start..]
        .find("touch := TouchArea {")
        .map(|offset| key_start + offset)
        .expect("the scrub TouchArea must follow the key handler");
    let key_region = &region[key_start..key_end];
    for key in [
        "Key.UpArrow",
        "Key.RightArrow",
        "Key.DownArrow",
        "Key.LeftArrow",
        "Key.PageUp",
        "Key.PageDown",
        "Key.Home",
        "Key.End",
    ] {
        assert!(
            key_region.contains(key),
            "the key handler must map {key} to a step op"
        );
    }
    assert!(
        key_region.contains("root.step("),
        "the key handler must route accepted keys through the step function"
    );
    assert!(
        key_region.contains("return reject;"),
        "the key handler must reject unhandled keys so global shortcuts keep working"
    );

    // Click-to-focus: the pointer-down arm hands keyboard focus to the FocusScope
    // (so a click, not a hover, enables stepping) without committing.
    assert!(
        region.contains("key-focus.focus();"),
        "a pointer press must focus the slider's FocusScope for click-to-focus stepping"
    );

    // The `moved` scrub handler streams the local preview and must never commit.
    let moved_start = region
        .find("moved => {")
        .expect("FlatSlider must scrub in a `moved` handler");
    let pointer_start = region[moved_start..]
        .find("pointer-event(event) => {")
        .map(|offset| moved_start + offset)
        .expect("the pointer-event handler must follow the moved handler");
    let moved = &region[moved_start..pointer_start];
    assert!(
        moved.contains("root.preview = ControlLogic.value-from-pointer("),
        "the moved handler must stream the local preview"
    );
    assert!(
        !moved.contains("root.edited("),
        "the moved handler must never commit -- preview only"
    );

    // The `moved` scrub callback streams the clamped preview to opt-in consumers
    // (the assets thumb-zoom slider reflows tiles live). It fires from EXACTLY the
    // two scrub sites that seed the preview -- the pointer-down press and the
    // drag-move -- and never from a commit path (keyboard step, inline field,
    // release), so a stream never rides alongside a second commit.
    assert_eq!(
        region.matches("root.moved(").count(),
        2,
        "moved must stream from exactly the two scrub sites (press-seed and drag-move)"
    );
    assert!(
        moved.contains("root.moved("),
        "the drag-move scrub must stream the live value through moved"
    );

    // Inside the pointer-event handler, the only commit lives under the release
    // (`up`) branch: the pointer-down arm and the `cancel` abort do not commit.
    let pointer = &region[pointer_start..];
    let up_branch = pointer
        .find("PointerEventKind.up")
        .expect("the pointer-event handler must have a release branch");
    let before_release = &pointer[..up_branch];
    assert!(
        !before_release.contains("root.edited("),
        "neither the pointer-down arm nor the cancel abort may commit"
    );
    assert!(
        before_release.contains("root.moved("),
        "the pointer-down press-seed must stream the live value through moved"
    );

    // The double-click opens the inline editor rather than committing.
    assert!(
        region.contains("double-clicked => {"),
        "FlatSlider must open its inline editor on double-click"
    );
    assert!(
        region.contains("root.editing = true;"),
        "double-click must swap in the inline FlatField for exact numeric entry"
    );
}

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
