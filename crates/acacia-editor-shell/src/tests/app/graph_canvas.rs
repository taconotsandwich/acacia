//! Graph canvas gesture contracts: FlatSlider capture-safe commits, node drag
//! and drag-preview snapping, subtree port/property rendering, wire drag,
//! marquee selection, and the transient hit-test hover path.

/// INVARIANT: FlatSlider never commits mid-gesture. Its intended consumer (the
/// graph's native property rows) rebuilds its for-loop row models on every
/// committed edit, which destroys the delegate items and kills the slider's
/// TouchArea pointer capture. So a scrub streams a LOCAL preview only, and
/// `edited()` fires solely from discrete single commits -- the pointer-release
/// commit, the inline FlatField's Enter commit, and one keyboard step per
/// keypress -- never from the `moved` scrub handler or the pointer-down arm. This
/// pins the capture-safe commit model at the source level. The scrub additionally
/// forwards that clamped preview through the `moved` callback to consumers that opt
/// in (the assets thumb-zoom slider), which is purely additive and still never
/// commits.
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
/// A Graph node drag must retain the Slint touch area's pointer capture until
/// release. Calling the editor selection route on pointer-down synchronously
/// rebuilds the Graph row model, destroys that touch area, and leaves the grab
/// cursor looking interactive while every drag is inert.
#[test]
fn graph_node_drag_defers_refreshing_selection_until_release() {
    let panel = include_str!("../../../ui/panels/graph.slint");
    let drag_start = panel
        .find("// Keep pointer-down entirely local.")
        .expect("Graph drag must document its pointer-capture boundary");
    let release = panel[drag_start..]
        .find("} else if (root.drag-node-id == node.id")
        .map(|offset| drag_start + offset)
        .expect("Graph drag must have a release branch");
    let pointer_down = &panel[drag_start..release];
    assert!(pointer_down.contains("root.drag-node-id = node.id;"));
    assert!(
        !pointer_down.contains("GraphContract.graph-select-element("),
        "pointer-down selection refreshes the Graph rows and loses capture"
    );

    let release = &panel[release..];
    assert!(release.contains("GraphContract.graph-move-node("));
    assert!(release.contains("GraphContract.graph-select-element("));

    let actions = include_str!("../../app/graph_actions.rs");
    let move_handler = actions
        .find("graph.on_graph_move_node")
        .expect("Graph move handler must be wired");
    let move_handler = &actions[move_handler..];
    let move_call = move_handler
        .find("session.move_graph_node")
        .expect("Graph move handler must commit the authored move");
    let select_call = move_handler
        .find("session.select_graph_element_by_id")
        .expect("Graph move handler must select during the same refresh");
    assert!(move_call < select_call);
}

/// INVARIANT: the node-drag preview path snaps transiently only. The moved handler
/// streams `graph-drag-preview` (which resolves grid + alignment snapping and
/// publishes the preview props) but must never commit the move or a selection --
/// committing mid-drag reprojects the row model and destroys the TouchArea's
/// pointer capture, the same failure the defer-selection invariant guards against.
/// The move is committed solely on release, and the handler itself stays
/// non-committing (no session borrow, no run_command).
#[test]
fn graph_drag_preview_snaps_transiently_without_committing() {
    let panel = include_str!("../../../ui/panels/graph.slint");

    // The node-drag moved handler: from its boundary marker to the port overlay.
    // It streams the preview only; it never commits the move or a selection.
    let moved_start = panel
        .find("// Node-drag move:")
        .expect("the node drag must document its moved-handler boundary");
    let moved_end = panel[moved_start..]
        .find("// Ports sit above node drag handles.")
        .map(|offset| moved_start + offset)
        .expect("the port overlay must follow the node drag moved handler");
    let moved = &panel[moved_start..moved_end];
    assert!(
        moved.contains("GraphContract.graph-drag-preview("),
        "the moved handler must stream the transient snap preview"
    );
    assert!(
        !moved.contains("GraphContract.graph-move-node("),
        "the moved handler must stay transient (no move commit)"
    );
    assert!(
        !moved.contains("GraphContract.graph-select-element("),
        "the moved handler must stay transient (no selection reprojection)"
    );

    // The preview streams from exactly one place (the moved handler) and the move
    // commits from exactly one place (the release branch).
    assert_eq!(
        panel.matches("GraphContract.graph-drag-preview(").count(),
        1,
        "the drag preview must stream from the moved handler alone"
    );
    assert_eq!(
        panel.matches("GraphContract.graph-move-node(").count(),
        1,
        "the node move must commit exactly once, on release"
    );

    // The handler resolves the snap through the pure query and publishes only the
    // transient preview props -- no session borrow, no committed command.
    let actions = include_str!("../../app/graph_actions.rs");
    let start = actions
        .find("graph.on_graph_drag_preview")
        .expect("the drag-preview handler must be wired");
    let rest = &actions[start + "graph.on_graph_drag_preview".len()..];
    let end = rest
        .find("graph.on_graph_connect_ports")
        .unwrap_or(rest.len());
    let body = &rest[..end];
    assert!(
        !body.contains("run_command"),
        "graph-drag-preview must not commit a command or trigger a reprojection"
    );
    assert!(
        !body.contains("actions.session()"),
        "graph-drag-preview must not borrow the editor session"
    );
    assert!(
        body.contains("graph_drag_snap_surface"),
        "graph-drag-preview must resolve the snap through the pure geometry query"
    );
    assert!(
        body.contains("set_graph_snap_authored_x") && body.contains("set_graph_guide_rows"),
        "graph-drag-preview must publish the transient snapped position and guides"
    );
}

/// Overlapping nodes must occlude cleanly: a topmost node fully covers an earlier
/// one it overlaps, instead of the occluded node's ports and property controls
/// painting through the node above. The fix renders each node's ports and property
/// rows INSIDE that node's own body subtree (integer repeaters indexing the node's
/// contiguous slice of the flat port/property models), so paint and input both
/// follow model order -- agreeing with the Rust topmost_rect_hit greatest-id rule.
/// That also makes commit 52a90eee's per-row drag-follow delta redundant: children
/// positioned node-relatively ride the body's snapped position for free.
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

/// The drag-to-connect gesture obeys the same capture invariant as the node
/// drag: a press on a port arms only local state, the moved handler streams the
/// preview without touching the bridge, and the connection is committed solely
/// on release. Committing (or selecting) on pointer-down would refresh the port
/// rows and destroy the source TouchArea's grab before the drag could resolve.
#[test]
fn graph_wire_drag_commits_connection_only_on_release() {
    let panel = include_str!("../../../ui/panels/graph.slint");

    // Pointer-down region: from the wire-drag boundary comment to the release
    // branch. It arms the source port but must not commit or reproject.
    let down_start = panel
        .find("// Keep the wire-drag pointer-down local.")
        .expect("the wire drag must document its pointer-capture boundary");
    let up_start = panel[down_start..]
        .find("} else if (root.wire-drag-armed")
        .map(|offset| down_start + offset)
        .expect("the wire drag must have a release branch");
    let pointer_down = &panel[down_start..up_start];
    assert!(pointer_down.contains("root.wire-from-port = port.id;"));
    assert!(
        !pointer_down.contains("GraphContract.graph-connect-ports("),
        "pointer-down must not commit a connection (it would drop pointer capture)"
    );
    assert!(
        !pointer_down.contains("GraphContract.graph-select-element("),
        "pointer-down selection refreshes the port rows and loses capture"
    );

    // The moved handler streams the cursor only; it never crosses the bridge.
    let moved_start = panel[up_start..]
        .find("// Wire-drag move:")
        .map(|offset| up_start + offset)
        .expect("the wire drag must have a moved handler");
    let up_branch = &panel[up_start..moved_start];
    assert!(
        up_branch.contains("GraphContract.graph-connect-ports("),
        "the release branch must commit the drag-to-connect through the session gate"
    );

    let moved_end = panel[moved_start..]
        .find("Timer {")
        .map(|offset| moved_start + offset)
        .expect("the port dwell Timer must follow the moved handler");
    let moved = &panel[moved_start..moved_end];
    assert!(
        !moved.contains("GraphContract.graph-connect-ports("),
        "the moved handler must stay transient (no connection commit)"
    );
    assert!(
        !moved.contains("GraphContract.graph-select-element("),
        "the moved handler must stay transient (no selection reprojection)"
    );
}

/// Drag-to-connect commits only when the Slint-side compatibility gate accepts
/// the drop target. Dropping a wire on an incompatible port (a type/topology
/// mismatch -- e.g. a color output onto a float input) must NOT cross the
/// bridge: it stamps the transient wire-reject-port-id flash and commits
/// nothing, closing the silent-rejection gap. Capacity and other session-side
/// refusals stay silent by design -- only the mismatch the Slint side can
/// already see (mirrored from the preview's wire-compatible tint) is flashed.
#[test]
fn graph_wire_drag_gates_connect_on_compatibility_and_flashes_rejects() {
    let panel = include_str!("../../../ui/panels/graph.slint");

    // Bound the scan to the drag-to-connect release sub-branch: from its marker
    // comment to the sub-threshold (click-then-click) release branch.
    let start = panel
        .find("// Drag-to-connect resolves against the port")
        .expect("the drag-to-connect release branch must document its gate");
    let end = panel[start..]
        .find("} else if (event.kind == PointerEventKind.up) {")
        .map(|offset| start + offset)
        .expect("the sub-threshold release branch must follow the drag-to-connect one");
    let region = &panel[start..end];

    // The connect crosses the bridge exactly once in this branch, and only from
    // behind the compatibility gate -- never on an unconditional port drop.
    assert_eq!(
        region.matches("GraphContract.graph-connect-ports(").count(),
        1,
        "the drag-to-connect branch must commit at most one connection"
    );
    let gate = region
        .find("if (root.wire-hover-compatible) {")
        .expect("the connect must sit behind the wire-hover-compatible gate");
    let connect = region
        .find("GraphContract.graph-connect-ports(")
        .expect("the drag-to-connect branch must commit through the session gate");
    assert!(
        gate < connect,
        "graph-connect-ports must be gated by the compatibility check, not fire on any port drop"
    );

    // The reject branch is purely local feedback: it stamps the transient flash
    // id on the dropped port and touches no contract global (no commit, no
    // reprojection, no hit-test) -- the whole point of a Slint-local fix.
    let reject_start = region
        .find("} else if (root.wire-hover-port-id != \"\"")
        .expect("an incompatible drop must have a reject branch");
    let reject = &region[reject_start..];
    assert!(
        reject.contains("root.wire-reject-port-id = root.wire-hover-port-id;"),
        "the reject branch must arm the transient flash on the dropped port"
    );
    assert!(
        !reject.contains("EditorBridge") && !reject.contains("GraphContract"),
        "the reject branch must stay Slint-local -- no contract calls on an incompatible drop"
    );

    // The flash is transient (a timer clears wire-reject-port-id so the ring is a
    // brief pulse) and rendered as a ring in the theme error token.
    assert!(
        panel.contains("triggered => { root.wire-reject-port-id = \"\"; }"),
        "a timer must clear the transient reject flash"
    );
    assert!(
        panel.contains("self.wire-rejected ? Theme.error-text"),
        "a rejected port must ring in the theme error token"
    );
}

/// The marquee gesture obeys the same capture invariant as the node and wire
/// drags: a press over empty canvas arms only local state, the moved handler
/// tracks the band without crossing the bridge, and the set selection is
/// committed solely on release. Committing on pointer-down (or during the drag)
/// would reproject the graph rows and destroy nav's pointer capture before the
/// band could resolve.
#[test]
fn graph_marquee_commits_selection_only_on_release() {
    let panel = include_str!("../../../ui/panels/graph.slint");

    let focus_start = panel
        .find("focus-scope := FocusScope")
        .expect("the canvas FocusScope must exist");
    let keys_start = panel[focus_start..]
        .find("key-pressed(event) => {")
        .map(|offset| focus_start + offset)
        .expect("the canvas FocusScope must handle keys");
    let keys_end = panel[keys_start..]
        .find("Timer {")
        .map(|offset| keys_start + offset)
        .expect("the focus timer must follow the canvas key handler");
    let keys = &panel[keys_start..keys_end];
    assert!(
        keys.contains("event.modifiers.control && (event.text == \"a\" || event.text == \"A\")")
            && keys.contains("GraphContract.graph-select-all()"),
        "Ctrl/Cmd+A must route through the graph select-all callback"
    );

    // Pointer-down region: the down-target disambiguation arms the marquee, but
    // must not commit or reproject. Bounded to nav's pointer-up branch.
    let down_start = panel
        .find("// Down-target disambiguation:")
        .expect("the marquee must document its down-target disambiguation");
    let up_start = panel[down_start..]
        .find("} else if (event.kind == PointerEventKind.up")
        .map(|offset| down_start + offset)
        .expect("nav must have a pointer-up branch");
    let pointer_down = &panel[down_start..up_start];
    assert!(pointer_down.contains("root.marquee-armed = true;"));
    assert!(
        !pointer_down.contains("GraphContract.graph-marquee-select("),
        "pointer-down must not commit the marquee (it would drop pointer capture)"
    );

    // Release region: from the marquee-release marker to the idle-move branch. It
    // is the sole site of the graph-marquee-select commit.
    let release_start = panel
        .find("// Marquee release:")
        .expect("the marquee must document its release branch");
    let release_end = panel[release_start..]
        .find("} else if (event.kind == PointerEventKind.move)")
        .map(|offset| release_start + offset)
        .expect("the pointer-up branch must precede the idle-move branch");
    let release = &panel[release_start..release_end];
    assert!(
        release.contains("GraphContract.graph-marquee-select("),
        "the release branch must commit the set selection through the session gate"
    );

    // Moved region: from the marquee-drag marker to the scroll-event handler. It
    // tracks the band only; it never crosses the bridge.
    let moved_start = panel
        .find("// Marquee drag:")
        .expect("the marquee must have a moved handler");
    let moved_end = panel[moved_start..]
        .find("scroll-event(event) => {")
        .map(|offset| moved_start + offset)
        .expect("the scroll-event handler must follow the marquee drag branch");
    let moved = &panel[moved_start..moved_end];
    assert!(
        !moved.contains("GraphContract.graph-marquee-select("),
        "the moved handler must stay transient (no selection commit)"
    );

    // The panel invokes graph-marquee-select exactly once: on release.
    assert_eq!(
        panel.matches("GraphContract.graph-marquee-select(").count(),
        1,
        "the marquee must commit exactly once, on release"
    );

    // The handler classifies the band with the pure geometry query and commits a
    // single set-selection transaction.
    let actions = include_str!("../../app/graph_actions.rs");
    let handler = actions
        .find("graph.on_graph_marquee_select")
        .expect("the marquee handler must be wired");
    let rest = &actions[handler + "graph.on_graph_marquee_select".len()..];
    let end = rest.find("graph.on_graph_select_all").unwrap_or(rest.len());
    let body = &rest[..end];
    assert!(
        body.contains("graph_elements_in_rect_surface"),
        "the marquee handler must classify the band through the pure geometry query"
    );
    assert!(
        body.contains("session.select_graph_elements"),
        "the marquee handler must commit the set selection through the session"
    );

    let select_all = &actions[actions.find("graph.on_graph_select_all").unwrap()..];
    let select_all = &select_all[..select_all
        .find("graph.on_graph_delete_selection")
        .unwrap_or(select_all.len())];
    assert!(
        select_all.contains("session.select_graph_elements(elements, false)"),
        "select-all must replace selection through one non-additive transaction"
    );
}

/// INVARIANT: the graph-hit-test handler is a transient hover query. It must
/// publish the hover props (kind/id + the hovered wire id) WITHOUT committing an
/// editor command or reprojecting -- a `run_command` here would rebuild the row
/// model on every idle pointer move and destroy pointer capture mid-gesture, the
/// same failure the drag-invariant guards against.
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
        body.contains("graph_hit_at_surface"),
        "graph-hit-test must classify the point through the pure hit-test query"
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
