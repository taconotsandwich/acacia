//! Graph native property and popover contracts: property commit routing by
//! component sign, enum popover open, native nav release-selection, the
//! create-search filter path, and popover close paths re-homing window focus.
//! Re-homed from the pre-V1 feature branch tip (645c046f).

use super::*;

/// Build a live service with an open single-node graph whose node carries the
/// given properties, and return the node id. Mirrors `open_graph_pan_fixture` but
/// seeds real authored properties so the native node-body commit path can be
/// driven against them.
fn open_graph_property_fixture(
    filename: &str,
    node_props: &[(&str, acacia_graph::GraphValue)],
) -> (EditorService, tempfile::TempDir, acacia_graph::NodeId) {
    use acacia_graph::{
        descriptor, GraphDocument, GraphId, GraphNode, GraphSourceDocument, NodeId,
    };

    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("project");
    let (mut service, _project) = EditorService::create_project(&project_dir, None).unwrap();
    let rel = format!("assets/graphs/{filename}.acaciadata");
    let source_file = project_dir.join(&rel);
    std::fs::create_dir_all(source_file.parent().unwrap()).unwrap();

    let node_id = NodeId::new();
    let mut node = GraphNode {
        id: node_id,
        kind: descriptor("test.editor.node").unwrap(),
        kind_version: 1,
        position: [40.0, 40.0],
        authored_size: Some([200.0, 120.0]),
        parent: None,
        properties: Default::default(),
        ports: Vec::new(),
        extensions: Default::default(),
    };
    for (key, value) in node_props {
        node.properties
            .insert(descriptor(key).unwrap().key, value.clone());
    }
    let mut document =
        GraphDocument::new(GraphId::new(), descriptor("test.editor.graph").unwrap(), 1);
    document.nodes.push(node);
    let canonical = GraphSourceDocument::from_graph(document).unwrap();
    std::fs::write(&source_file, canonical.source_bytes()).unwrap();

    service.refresh_assets();
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == rel)
        .expect("the graph source must register as an asset")
        .id
        .clone();
    service.select_asset(&asset_id);
    assert!(
        service.graph_snapshot().is_some(),
        "selecting the graph asset must open a session"
    );
    (service, temp, node_id)
}

/// Read a node's current authored property value from the live snapshot.
fn graph_node_property(
    service: &EditorService,
    node: acacia_graph::NodeId,
    property: &str,
) -> acacia_graph::GraphValue {
    let snapshot = service.graph_snapshot().unwrap();
    snapshot
        .document
        .node(node)
        .expect("the fixture node must be present")
        .properties
        .get(&acacia_graph::descriptor(property).unwrap().key)
        .expect("the property must be authored")
        .clone()
}

/// The native node-body commit callback (`graph-commit-property`) routes by the
/// component sign to the two by-text setters: a negative component is a whole-value
/// edit, a non-negative component splices a single channel. Driving the extracted
/// router against a live service proves both arms land the intended transaction on
/// the intended shape -- the same router the raster html-pointer/-key branches now
/// share, so the two input worlds are one code path.
#[test]
fn graph_commit_property_routes_by_component_sign() {
    use acacia_graph::GraphValue;

    let (mut service, _temp, node) = open_graph_property_fixture(
        "commit",
        &[
            ("test.editor.scalar", GraphValue::F64(0.5)),
            ("test.editor.vec3", GraphValue::Vec3([1.0, 2.0, 3.0])),
        ],
    );
    let node = node.to_string();

    // component < 0 -> whole-value setter (set_graph_node_property_by_text).
    let result = super::super::graph_actions::commit_graph_property_by_component(
        &mut service,
        &node,
        "test.editor.scalar",
        -1,
        "0.75",
    );
    assert!(
        result.is_success(),
        "the scalar whole-value commit must land"
    );
    assert_eq!(
        graph_node_property(&service, node.parse().unwrap(), "test.editor.scalar"),
        GraphValue::F64(0.75)
    );

    // component >= 0 -> per-channel setter (set_graph_node_property_component_by_text).
    // Only channel 1 changes; the others are supplied unchanged. If this routed to
    // the whole-value setter instead, parsing "9" as a 3-component Vec3 would fail
    // and the value would not change -- so [1, 9, 3] proves the per-channel route.
    let result = super::super::graph_actions::commit_graph_property_by_component(
        &mut service,
        &node,
        "test.editor.vec3",
        1,
        "9",
    );
    assert!(result.is_success(), "the per-channel commit must land");
    assert_eq!(
        graph_node_property(&service, node.parse().unwrap(), "test.editor.vec3"),
        GraphValue::Vec3([1.0, 9.0, 3.0])
    );
}

/// The native enum button callback (`graph-open-enum`) runs the pure option query
/// and opens the existing enum popover anchored at the passed surface point -- it
/// never commits (the single transaction is the row select that follows). The live
/// arm proves the query the handler runs yields options for an authored enum; the
/// scan arm proves the handler wiring (query -> non-empty -> open at the anchor,
/// no run_command).
#[test]
fn graph_open_enum_handler_queries_options_and_opens_popover() {
    use acacia_graph::{descriptor, GraphValue};

    // Live: the query the handler runs returns the enum's options (at least the
    // node's current value, flagged selected).
    let (service, _temp, node) = open_graph_property_fixture(
        "enum",
        &[(
            "test.editor.mode",
            GraphValue::Enum(descriptor("test.editor.mode.linear").unwrap().key),
        )],
    );
    let options = service.graph_node_property_options(&node.to_string(), "test.editor.mode");
    assert!(
        options.iter().any(|option| option.selected),
        "the option query must surface the node's current enum value"
    );

    // Scan: the handler is a non-committing query-then-open, anchored at the passed
    // surface coords.
    let actions = include_str!("../graph_actions.rs");
    let start = actions
        .find("bridge.on_graph_open_enum")
        .expect("graph-open-enum handler must be wired");
    let rest = &actions[start + "bridge.on_graph_open_enum".len()..];
    let end = rest.find("bridge.on_").unwrap_or(rest.len());
    let body = &rest[..end];
    assert!(
        body.contains("graph_node_property_options"),
        "graph-open-enum must query the option set through the pure read-only query"
    );
    assert!(
        body.contains("open_graph_enum_popover") && body.contains("[surface_x, surface_y]"),
        "graph-open-enum must open the popover anchored at the passed surface point"
    );
    assert!(
        !body.contains("run_command"),
        "graph-open-enum must not commit (the row select is the sole transaction)"
    );
}

/// INVARIANT: the nav TouchArea records a group/note/edge press purely locally and
/// commits the selection only on an un-dragged release -- the same capture
/// invariant the node drag and marquee hold. Native rendering is the panel's only
/// pipeline, so the HTML raster pointer/key path and its frame-ready gate are gone.
#[test]
fn graph_native_nav_selects_group_note_edge_only_on_release() {
    let panel = include_str!("../../../ui/panels/graph.slint");

    // The down branch records the classified target locally: it must not commit a
    // selection on press. Bounded to nav's pointer-up branch.
    let native_down = panel
        .find("// Group/note/edge press: record the classified target")
        .expect("the nav down handler must document its group/note/edge branch");
    let native_down_end = panel[native_down..]
        .find("} else if (event.kind == PointerEventKind.up")
        .map(|offset| native_down + offset)
        .expect("the down branch must precede the pointer-up branch");
    let down = &panel[native_down..native_down_end];
    assert!(
        down.contains("root.native-down-kind = EditorBridge.graph-hover-kind;"),
        "the down branch must record the classified target locally"
    );
    assert!(
        !down.contains("EditorBridge.graph-select-element("),
        "the down branch must not commit a selection on press"
    );

    // The release branch: it is the sole site of the group/note/edge selection.
    let native_up = panel
        .find("// Group/note/edge release:")
        .expect("the nav up handler must document its release branch");
    let native_up_end = panel[native_up..]
        .find("} else if (event.kind == PointerEventKind.move)")
        .map(|offset| native_up + offset)
        .expect("the release branch must precede the idle-move branch");
    let up = &panel[native_up..native_up_end];
    assert!(
        up.contains("EditorBridge.graph-select-element(")
            && up.contains("root.native-down-kind")
            && up.contains("event.modifiers.shift"),
        "the release must fire the additive-aware selection from the recorded target"
    );
    assert!(
        up.contains("event.kind == PointerEventKind.up") && up.contains("!root.native-down-moved"),
        "the selection must fire only on an un-dragged up (the capture invariant)"
    );

    // The HTML raster pointer/key path and its frame-ready gate are gone: native
    // rendering is the panel's only pipeline.
    assert!(
        !panel.contains("EditorBridge.graph-html-pointer("),
        "the raster pointer dispatch must be gone"
    );
    assert!(
        !panel.contains("EditorBridge.graph-html-key("),
        "the raster key dispatch must be gone"
    );
    assert!(
        !panel.contains("graph-frame-ready"),
        "the frame-ready gate must be gone"
    );
}

/// INVARIANT: the create popover's search is a transient re-projection, and node
/// creation still routes solely through the existing create-node commit path.
///
/// Typing into the search field drives `graph-create-filter-changed`, whose Rust
/// handler must only re-rank the cached source options into the popover row model
/// (`refresh_graph_create_rows`) -- never `run_command`, never a service borrow.
/// A `run_command` here would rebuild the graph row model on every keystroke and
/// reproject the surface mid-popover. Every create route (a row click and the
/// Enter/`+` fallback) must funnel through `create-node`, which is the sole caller
/// of `EditorBridge.graph-create-node`, so the search adds no second commit path.
#[test]
fn graph_create_search_filters_transiently_and_creates_through_the_existing_path() {
    let actions = include_str!("../graph_actions.rs");
    let start = actions
        .find("bridge.on_graph_create_filter_changed")
        .expect("the create-filter handler must be wired");
    // Bound the scan to this handler: end at the next callback wiring.
    let rest = &actions[start + "bridge.on_graph_create_filter_changed".len()..];
    let end = rest.find("bridge.on_").unwrap_or(rest.len());
    let body = &rest[..end];
    assert!(
        !body.contains("run_command"),
        "graph-create-filter-changed must not commit a command or trigger a reprojection"
    );
    assert!(
        !body.contains("service."),
        "graph-create-filter-changed must not borrow the editor service (it re-ranks \
             the cached source, not a fresh query)"
    );
    assert!(
        body.contains("set_graph_create_filter") && body.contains("refresh_graph_create_rows"),
        "graph-create-filter-changed must store the filter and re-rank the popover rows"
    );

    // The re-rank runs through the pure, unit-tested ranking function, and the
    // source is cached rather than re-borrowed per keystroke.
    let surface = include_str!("../graph_surface.rs");
    assert!(
        surface.contains("rank_graph_create_options"),
        "the popover rows must be ranked through the pure graph_projection helper"
    );
    assert!(
        surface.contains("GRAPH_CREATE_SOURCE"),
        "the unfiltered create options must be cached shell-side for the filter to re-rank"
    );

    // Every creation path goes through create-node, the single caller of the
    // existing graph-create-node commit. Enter routes via create-highlighted, and
    // the search field only ever fires the transient filter callback.
    let panel = include_str!("../../../ui/panels/graph.slint");
    assert_eq!(
        panel.matches("EditorBridge.graph-create-node(").count(),
        1,
        "node creation must commit through exactly one graph-create-node call site"
    );
    assert!(
        panel.contains("EditorBridge.graph-create-filter-changed(value)"),
        "typing must drive the live filter through graph-create-filter-changed"
    );
    assert!(
        panel.contains("root.create-highlighted()"),
        "Enter in the search field must create the highlighted entry"
    );
    // The search field never opens a parallel create path: its accept handler
    // delegates to create-highlighted, which calls create-node like a row click.
    let field_start = panel
        .find("search-field := FlatField")
        .expect("the popover must host the search field");
    let field = &panel[field_start..];
    assert!(
        !field[..field.find("FlatButton").unwrap_or(field.len())]
            .contains("EditorBridge.graph-create-node("),
        "the search field must not commit a node directly -- it routes through create-node"
    );
}

/// INVARIANT: every graph create/enum popover close site re-homes window focus.
/// Both popovers grab keyboard focus on open -- the create popover's search
/// FlatField calls set-text-focus(true), latching the shared text-input-focused
/// gate, and the enum popover's enum-nav FocusScope takes focus. Closing tears the
/// focused element down before its deferred `changed has-focus` blur can run, so
/// the FlatField's set-text-focus(false) + restore-root-focus() never fire: the
/// gate latches true (menu accelerators die) and window focus parks on the
/// destroyed element (the F/Space/Delete canvas keys go dead), until the user
/// focuses and blurs some other real field. Each close site must therefore
/// re-home the window root -- `EditorActions.focus-window-root()` in Slint, or
/// `window.invoke_give_root_focus()` for the Rust-owned enum close -- so the root
/// scope's `changed has-focus` clears the gate, mirroring the inspector's
/// reference/component pickers.
///
/// The window root itself handles no keys, so a re-home alone parks focus dead on
/// it: the canvas F/Space/Delete keys stay unresponsive until the next click. Every
/// Slint-side close site therefore PAIRS the re-home with a canvas-refocus pulse, in
/// that order -- `focus-window-root()` first to clear the latch / re-arm the chain,
/// then a `root.canvas-refocus-request += 1;` bump. The canvas FocusScope
/// (`focus-scope`) is scoped to the `canvas` subtree and cannot be named from these
/// root-level close handlers, so the sites cannot call `focus-scope.focus()` directly;
/// they bump the root pulse instead, and a Timer beside the FocusScope (armed while
/// request != served) calls focus-scope.focus() and stamps the counter served,
/// handing key focus back to the canvas so the shortcuts stay live after the close.
/// The Timer is load-bearing: a `changed` callback on a mirror property was tried
/// first and never fired live -- nothing read the mirror, and Slint evaluates
/// bindings lazily, so the bump never propagated. The Timer's `running` binding is
/// what keeps the pulse observed. The sole exception is the canvas FocusScope's own
/// Escape branch: it fires only while that live scope holds focus, so it must NOT
/// re-home (that would merely steal canvas focus). The Rust-owned enum-select close
/// cannot reach the pulse either, so it re-homes only.
#[test]
fn graph_popover_close_paths_restore_window_focus() {
    let panel = include_str!("../../../ui/panels/graph.slint");

    // Slice of `src` from the first `start_anchor` to the next `end_anchor`.
    fn between<'a>(src: &'a str, start_anchor: &str, end_anchor: &str) -> &'a str {
        let start = src
            .find(start_anchor)
            .unwrap_or_else(|| panic!("graph.slint: anchor not found: `{start_anchor}`"));
        let tail = &src[start..];
        let end = tail.find(end_anchor).unwrap_or_else(|| {
            panic!("graph.slint: `{end_anchor}` not found after `{start_anchor}`")
        });
        &tail[..end]
    }

    // A Slint-side close site must re-home the window root and THEN return key focus
    // to the canvas scope -- `focus-window-root()` before the `canvas-refocus-request`
    // bump -- or the canvas keys park dead on the keyless window root after the close.
    // The close sites live at the panel root, outside the `canvas` subtree, so they
    // cannot name the canvas-scoped `focus-scope` directly; they bump the root refocus
    // pulse instead, which the canvas FocusScope mirrors and reacts to with self.focus().
    fn returns_key_focus_to_canvas(site: &str, label: &str) {
        let rehome = site
            .find("EditorActions.focus-window-root();")
            .unwrap_or_else(|| {
                panic!("{label} must re-home the window root via EditorActions.focus-window-root()")
            });
        let refocus = site
            .find("root.canvas-refocus-request += 1;")
            .unwrap_or_else(|| {
                panic!(
                    "{label} must return key focus to the canvas by bumping \
                 root.canvas-refocus-request so F/Space/Delete stay live after the close"
                )
            });
        assert!(
            rehome < refocus,
            "{label} must call focus-window-root() BEFORE bumping canvas-refocus-request -- \
             re-home the root to clear the latch, then pulse key focus back to the canvas"
        );
    }

    // The shared indirection: `focus-scope` is scoped to the `canvas` subtree, so the
    // root-level close sites cannot name it. They bump the root `canvas-refocus-request`
    // pulse; a Timer beside the FocusScope runs while the bump is unserved, reclaims
    // key focus for the canvas, and stamps the counter served. NOT a `changed` mirror:
    // that variant never fired live because nothing observed the lazily-bound mirror.
    assert!(
        panel.contains("property <int> canvas-refocus-request:"),
        "graph.slint must declare the canvas-refocus-request pulse the close sites bump"
    );
    assert!(
        panel.contains("property <int> canvas-refocus-served:"),
        "graph.slint must declare the canvas-refocus-served stamp the pulse Timer writes"
    );
    let refocus_serve = between(
        panel,
        "running: root.canvas-refocus-request != root.canvas-refocus-served;",
        "}",
    );
    assert!(
        refocus_serve.contains("root.canvas-refocus-served = root.canvas-refocus-request;")
            && refocus_serve.contains("focus-scope.focus();"),
        "the refocus Timer must stamp the pulse served and hand key focus to focus-scope"
    );

    // (1) create-node(kind): the row-click / `+` button / Enter commit path closes
    // the popover, destroying the focused search FlatField.
    let create_node = between(
        panel,
        "function create-node(kind: string) {",
        "// Commit the highlighted palette entry",
    );
    assert!(
        create_node.contains("root.create-open = false;"),
        "create-node must close the create popover"
    );
    assert!(
        create_node.contains("EditorActions.focus-window-root();"),
        "create-node must re-home window focus after closing -- the destroyed search \
             FlatField never blurs, so text-input-focused would latch true"
    );
    returns_key_focus_to_canvas(create_node, "create-node");

    // The search field block hosts the open path and the cancelled (Escape) close.
    let search_field = between(panel, "search-field := FlatField", "FlatButton {");
    // Open path: park the window root BEFORE self.focus() so a stale latch from a
    // previous surface cannot survive the open (inspector picker precedent).
    let focus_at = search_field
        .find("self.focus();")
        .expect("the search field init must focus the field");
    assert!(
        search_field[..focus_at].contains("EditorActions.focus-window-root();"),
        "the search field init must park the window root before self.focus()"
    );
    // (3) cancelled: Escape while the popover is open closes through this handler.
    let cancelled_at = search_field
        .find("cancelled => {")
        .expect("the search field must wire a cancelled handler");
    let cancelled = &search_field[cancelled_at..];
    let cancelled = &cancelled[..cancelled
        .find('}')
        .expect("the cancelled handler must be brace-closed")];
    assert!(
        cancelled.contains("root.create-open = false;")
            && cancelled.contains("EditorActions.focus-window-root();"),
        "the search field cancelled handler must re-home window focus on close"
    );
    returns_key_focus_to_canvas(cancelled, "the search field cancelled handler");

    // (4a) create scrim: a click outside the create popover closes it. Mirrors the
    // enum scrim -- a full-size TouchArea sitting BEFORE the popover Rectangle (the
    // top-most sibling wins hit-testing, so the popover paints over it and absorbs
    // its own clicks), re-homing window focus so the destroyed search field cannot
    // latch text-input-focused.
    let create_block = between(
        panel,
        "if root.create-open: Rectangle {",
        "// Enum-value dropdown.",
    );
    let create_scrim_at = create_block
        .find("Full-panel scrim:")
        .expect("the create popover must carry a full-panel click-outside scrim");
    let create_popover_at = create_block
        .find("clip: true;")
        .expect("the create popover Rectangle must clip");
    assert!(
        create_scrim_at < create_popover_at,
        "the create scrim TouchArea must precede the popover Rectangle"
    );
    let create_scrim = &create_block[create_scrim_at..create_popover_at];
    assert!(
        create_scrim.contains("TouchArea {") && create_scrim.contains("width: 100%;"),
        "the create scrim must be a full-size TouchArea"
    );
    assert!(
        create_scrim.contains("root.create-open = false;")
            && create_scrim.contains("EditorActions.focus-window-root();"),
        "the create scrim's click-outside close must pair create-open = false with a \
             window-root re-home (the search field never blurs, so text-input-focused \
             would latch true)"
    );
    returns_key_focus_to_canvas(create_scrim, "the create scrim's click-outside close");

    // (4b) enum scrim: a click outside the enum popover closes it (the enum-nav
    // FocusScope holds focus, so it too parks on nothing without a re-home).
    let enum_scrim = between(
        panel,
        "if EditorBridge.graph-enum-field-open: Rectangle {",
        "enum-nav := FocusScope",
    );
    assert!(
        enum_scrim.contains("EditorBridge.graph-enum-field-open = false;")
            && enum_scrim.contains("EditorActions.focus-window-root();"),
        "the enum scrim's click-outside close must re-home window focus"
    );
    returns_key_focus_to_canvas(enum_scrim, "the enum scrim's click-outside close");

    // (5) enum-nav Escape branch: bounded to the enum-nav FocusScope, above its rows.
    let enum_nav = between(
        panel,
        "enum-nav := FocusScope {",
        "for option[index] in EditorBridge.graph-enum-field-rows:",
    );
    let esc_at = enum_nav
        .find("event.text == Key.Escape")
        .expect("enum-nav must handle Escape");
    let enum_escape = &enum_nav[esc_at..];
    let enum_escape = &enum_escape[..enum_escape
        .find("return accept;")
        .expect("the enum-nav Escape branch must return accept")];
    assert!(
        enum_escape.contains("EditorBridge.graph-enum-field-open = false;")
            && enum_escape.contains("EditorActions.focus-window-root();"),
        "the enum-nav Escape close must re-home window focus"
    );
    returns_key_focus_to_canvas(enum_escape, "the enum-nav Escape close");

    // Documented exception: the canvas FocusScope's Escape branch fires only while
    // that live scope holds focus, so it must NOT re-home (that would steal canvas
    // focus and break the F/Space/Delete keys after clearing a pending port).
    let canvas_scope = between(
        panel,
        "focus-scope := FocusScope {",
        "// Background navigation.",
    );
    let canvas_esc_at = canvas_scope
        .find("event.text == Key.Escape")
        .expect("the canvas FocusScope must handle Escape");
    let canvas_escape = &canvas_scope[canvas_esc_at..];
    let canvas_escape = &canvas_escape[..canvas_escape
        .find("accept")
        .expect("the canvas Escape branch must accept")];
    assert!(
        canvas_escape.contains("root.create-open = false;"),
        "the canvas Escape branch is still a create-popover close site"
    );
    assert!(
        !canvas_escape.contains("focus-window-root"),
        "the canvas Escape branch must NOT re-home the window root -- it keeps focus \
             on the live canvas scope"
    );

    // (6) Rust-owned enum close: graph-enum-field-select closes the popover for BOTH
    // the row click and the keyboard Enter path, so the re-home lands here (once) and
    // covers both. It must run after the close and before the commit reprojects.
    let actions = include_str!("../graph_actions.rs");
    let close_at = actions
        .find("bridge.set_graph_enum_field_open(false);")
        .expect("the enum-select handler must close the popover");
    let after_close = &actions[close_at..];
    let commit_at = after_close
        .find("run_command")
        .expect("the enum-select handler must commit through run_command");
    assert!(
        after_close[..commit_at].contains("window.invoke_give_root_focus()"),
        "the enum-select handler must re-home window focus after closing the popover \
             (covers the row-click AND keyboard-Enter close routes)"
    );
}
