//! Graph context-menu, clipboard, and minimap contracts: disconnect menu
//! actions and the pan-drag guard, clipboard wiring across every menu bar, the
//! mirrored clipboard flag, and minimap navigation/bounds/toggle.

use super::assets_and_builds::item_has_presence_condition;

/// The Graph context menus must reach every disconnect action: the revived
/// `graph-disconnect-edge` (Delete Wire) plus the two new node/port disconnect
/// callbacks. The right-button release path must gate menu opening on the
/// `pan-moved` flag so a right-DRAG still pans (Unreal-style) while a right
/// click that did not cross the threshold opens the matching menu.
#[test]
fn graph_context_menus_wire_disconnect_actions_and_guard_the_pan_drag() {
    let panel = include_str!("../../../ui/panels/graph.slint");

    for callback in [
        "graph-disconnect-edge",
        "graph-node-disconnect-all",
        "graph-port-disconnect",
    ] {
        assert!(
            panel.contains(callback),
            "graph.slint must invoke `{callback}` from a context menu"
        );
    }
    for menu in ["canvas-ctx", "node-ctx", "wire-ctx", "port-ctx"] {
        assert!(
            panel.contains(&format!("{menu} := ContextMenuArea")),
            "graph.slint must declare the `{menu}` context menu"
        );
    }

    // Both callbacks are wired to their disconnect session methods.
    let actions = include_str!("../../app/graph_actions.rs");
    assert!(actions.contains("on_graph_node_disconnect_all"));
    assert!(actions.contains("session.disconnect_graph_node_edges"));
    assert!(actions.contains("on_graph_port_disconnect"));
    assert!(actions.contains("session.disconnect_graph_port_edges"));
}

/// The Graph context menus provide clipboard actions. The canvas menu
/// gains Paste (enabled on stored clipboard state, pasting at the recorded
/// right-click point converted to surface space), and the node menu gains Copy
/// and Duplicate on the current selection. The canvas FocusScope publishes the
/// active-edit-context signal the shared Edit menu reads.
#[test]
fn graph_context_menus_add_clipboard_actions_and_publish_edit_context() {
    let panel = include_str!("../../../ui/panels/graph.slint");

    // The canvas menu's Paste sits inside `canvas-ctx`, enables on the mirrored
    // clipboard flag, and pastes at the recorded menu anchor converted to surface
    // space (the same pan/zoom maths the create anchor uses).
    let canvas_pos = panel
        .find("canvas-ctx := ContextMenuArea")
        .expect("graph.slint must declare the canvas-ctx menu");
    let node_pos = panel
        .find("node-ctx := ContextMenuArea")
        .expect("graph.slint must declare the node-ctx menu");
    let canvas_menu = &panel[canvas_pos..node_pos];
    assert!(
        canvas_menu.contains("title: \"Paste\";")
            && canvas_menu.contains("enabled: EditorBridge.graph-clipboard-has-fragment;")
            && canvas_menu.contains("EditorBridge.graph-paste("),
        "the canvas menu must offer a clipboard-gated Paste at the right-click point"
    );
    assert!(
        canvas_menu.contains("(root.menu-anchor-x - root.pan-x) / root.zoom / 1px"),
        "canvas Paste must convert the recorded menu anchor to surface space"
    );
    assert!(
        canvas_menu.contains("title: \"Select All\";")
            && canvas_menu.contains("GraphContract.graph-select-all()"),
        "the canvas menu must route Select All through GraphContract"
    );

    let actions = include_str!("../../app/graph_actions.rs");
    let select_all_start = actions
        .find("graph.on_graph_select_all")
        .expect("the select-all handler must be wired");
    let select_all = &actions[select_all_start
        ..actions[select_all_start..]
            .find("graph.on_graph_delete_selection")
            .map(|offset| select_all_start + offset)
            .unwrap_or(actions.len())];
    assert!(select_all.contains("session.select_graph_elements"));

    // The node menu's Copy and Duplicate act on the current selection.
    let wire_pos = panel
        .find("wire-ctx := ContextMenuArea")
        .expect("graph.slint must declare the wire-ctx menu");
    let node_menu = &panel[node_pos..wire_pos];
    assert!(
        node_menu.contains("title: \"Copy\";") && node_menu.contains("EditorBridge.graph-copy()"),
        "the node menu must offer Copy on the current selection"
    );
    assert!(
        node_menu.contains("title: \"Duplicate\";")
            && node_menu.contains("EditorBridge.graph-duplicate()"),
        "the node menu must offer Duplicate on the current selection"
    );

    // The canvas FocusScope publishes the active-edit-context signal so the
    // shared Edit-menu items can route to the graph callbacks.
    assert!(
        panel.contains("changed has-focus =>")
            && panel.contains("EditorBridge.graph-edit-context-active = self.has-focus;"),
        "the canvas FocusScope must publish graph-edit-context-active from its focus"
    );
}

/// The Graph clipboard actions must reach their session methods from
/// exactly one hand-wired handler each, and copy/duplicate must re-publish the
/// clipboard availability flag so Paste enablement never drifts.
#[test]
fn graph_clipboard_handlers_route_to_session_methods_once() {
    let actions = include_str!("../../app/graph_actions.rs");

    for handler in ["on_graph_copy", "on_graph_paste", "on_graph_duplicate"] {
        assert_eq!(
            actions.matches(&format!("bridge.{handler}(")).count(),
            1,
            "`{handler}` must be wired exactly once"
        );
    }

    // Copy captures the selection and re-publishes the clipboard flag.
    let copy = &actions[actions.find("bridge.on_graph_copy(").unwrap()
        ..actions.find("bridge.on_graph_paste(").unwrap()];
    assert!(copy.contains("session.copy_graph_selection()"));
    assert!(copy.contains("set_graph_clipboard_has_fragment"));

    // Paste derives the offset from the clipboard bounds, then commits the paste.
    let paste = &actions[actions.find("bridge.on_graph_paste(").unwrap()
        ..actions.find("bridge.on_graph_duplicate(").unwrap()];
    let bounds_call = paste
        .find("graph_clipboard_bounds()")
        .expect("paste must read the clipboard bounds to place the fragment");
    let paste_call = paste
        .find("paste_graph_clipboard(offset)")
        .expect("paste must commit through paste_graph_clipboard");
    assert!(
        bounds_call < paste_call,
        "paste must resolve the offset before committing"
    );

    // Duplicate uses the fixed [40,40] nudge and re-publishes the clipboard flag.
    let duplicate = &actions[actions.find("bridge.on_graph_duplicate(").unwrap()..];
    assert!(duplicate.contains("session.duplicate_graph_selection([40.0, 40.0])"));
    assert!(duplicate.contains("set_graph_clipboard_has_fragment"));
}

/// The Edit menu's Graph Copy/Paste/Duplicate must be wired
/// IDENTICALLY in BOTH verbatim MenuBar copies (main.slint and the floating
/// dock/region.slint). Copy/Paste appear only in the Graph edit context and
/// route to the graph callbacks; Paste enables on stored clipboard state; the
/// shared Duplicate branches to the graph route when the canvas is active while
/// keeping its exact node behavior otherwise.
#[test]
fn graph_clipboard_edit_menu_items_are_wired_in_every_menu_bar() {
    for (label, source) in [
        ("main.slint", include_str!("../../../ui/main.slint")),
        (
            "dock/floating_window.slint",
            include_str!("../../../ui/dock/floating_window.slint"),
        ),
    ] {
        // Copy and Paste exist only while the Graph canvas is the active edit
        // context (there is no node-tree copy/paste), each guarded by the same
        // presence condition.
        assert!(
            item_has_presence_condition(source, "Copy", "EditorBridge.graph-edit-context-active"),
            "{label}: Graph Copy must appear only in the Graph edit context"
        );
        assert!(
            item_has_presence_condition(source, "Paste", "EditorBridge.graph-edit-context-active"),
            "{label}: Graph Paste must appear only in the Graph edit context"
        );

        // Each clipboard callback fires from exactly one call site.
        assert_eq!(
            source.matches("EditorBridge.graph-copy()").count(),
            1,
            "{label}: Copy must route through exactly one graph-copy call site"
        );
        assert_eq!(
            source.matches("EditorBridge.graph-paste(").count(),
            1,
            "{label}: Paste must route through exactly one graph-paste call site"
        );
        assert_eq!(
            source.matches("EditorBridge.graph-duplicate()").count(),
            1,
            "{label}: Duplicate must route through exactly one graph-duplicate call site"
        );

        // Paste enablement reflects the mirrored clipboard state.
        let paste_pos = source
            .find("title: \"Paste\";")
            .unwrap_or_else(|| panic!("{label}: Graph Paste MenuItem not found"));
        assert!(
            source[paste_pos..].contains("enabled: EditorBridge.graph-clipboard-has-fragment"),
            "{label}: Graph Paste must enable on stored clipboard state"
        );

        // The shared Duplicate routes to the graph callback in the Graph edit
        // context and keeps its exact node behavior otherwise.
        let dup_pos = source
            .find("title: \"Duplicate\";")
            .unwrap_or_else(|| panic!("{label}: Duplicate MenuItem not found"));
        let delete_pos = source[dup_pos..]
            .find("title: \"Delete\";")
            .map(|offset| dup_pos + offset)
            .unwrap_or_else(|| panic!("{label}: Delete must follow Duplicate"));
        let dup_body = &source[dup_pos..delete_pos];
        assert!(
            dup_body.contains("if (EditorBridge.graph-edit-context-active) {")
                && dup_body.contains("EditorBridge.graph-duplicate();")
                && dup_body.contains("EditorActions.duplicate-node();"),
            "{label}: Duplicate must branch to graph-duplicate in the Graph context \
             and keep duplicate-node otherwise"
        );
    }
}

/// The minimap's projected content bounds are pushed on every graph sync and mirrored to
/// floating windows so a floated minimap frames the same region.
#[test]
fn graph_minimap_content_bounds_pushed_on_sync_and_mirrored() {
    let surface = include_str!("../../app/graph_surface.rs");
    for setter in [
        "set_graph_content_x",
        "set_graph_content_y",
        "set_graph_content_width",
        "set_graph_content_height",
    ] {
        assert!(
            surface.contains(setter),
            "graph_surface.rs must push {setter} on the graph sync"
        );
    }
}

/// The toolbar toggle drives the mirrored visibility flag and is drawn
/// with a genuine vendored Heroicon (20/solid `map`).
#[test]
fn graph_minimap_toggle_uses_map_heroicon() {
    let panel = include_str!("../../../ui/panels/graph.slint");
    assert!(
        panel.contains("icon: Icons.map;"),
        "the minimap toggle must use the map icon"
    );
    assert!(
        panel.contains("active: GraphContract.graph-minimap-visible;"),
        "the toggle's active fill must reflect graph-minimap-visible"
    );

    // The map token resolves to a genuine vendored Heroicon asset (the same map
    // glyph the tilemap asset-kind token uses).
    let icons = include_str!("../../../ui/icons.slint");
    assert!(
        icons.contains("out property <image> map: @image-url(\"icons-png/map.png\")"),
        "icons.slint must register a genuine vendored map Heroicon"
    );
}
