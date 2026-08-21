/// INVARIANT (finding E26): `FloatingPanelWindow`'s duplicated MenuBar is a
/// macOS-only concession (per-OS-window menu bars), so it must be gated on a
/// bridge flag set exactly once, from Rust, via `cfg!(target_os = "macos")` --
/// never unconditionally instantiated, and never gated by a Slint-side OS
/// check (which Slint has no portable way to express).
#[test]
fn floating_menu_bar_is_gated_to_macos() {
    let bridge_src = super::bridge_ui_source();
    let region_src = super::dock_region_ui_source();
    let dock_floating_src = include_str!("../../app/dock_floating.rs");

    assert!(
        bridge_src.contains("in property <bool> floating-menu-bar-enabled;"),
        "bridge.slint must declare the floating-menu-bar-enabled flag as an `in` property \
         (Rust sets it, Slint only reads it)"
    );
    assert!(
        region_src.contains("if EditorBridge.floating-menu-bar-enabled: MenuBar {"),
        "FloatingPanelWindow must gate its MenuBar on floating-menu-bar-enabled instead of \
         instantiating it unconditionally"
    );
    assert!(
        dock_floating_src.contains("set_floating_menu_bar_enabled(cfg!(target_os = \"macos\"))"),
        "dock_floating.rs must set the flag from cfg!(target_os = \"macos\") when showing a \
         floating panel"
    );
}

/// INVARIANT (finding E26): dragging a floating panel's own Slint-rendered tab
/// label streams through the SAME panel-drag-started/moved/dropped bridge
/// callbacks the docked tab strip uses, so MainWindow's existing drop-zone
/// hit-test can redock it on release. This only covers drags that start on the
/// tab label inside the floating window's content area, not the native OS
/// title bar (no portable way to observe that from Slint/winit today).
#[test]
fn floating_panel_tab_strip_streams_drag_back() {
    let region_src = super::dock_region_ui_source();

    let start = region_src
        .find("tab-drag-touch := TouchArea {")
        .expect("FloatingPanelWindow must host a drag-back TouchArea on its own tab label");
    let window_start = region_src
        .find("export component FloatingPanelWindow")
        .expect("FloatingPanelWindow must exist");
    assert!(
        start > window_start,
        "the drag-back TouchArea must live inside FloatingPanelWindow"
    );

    let end = region_src[start..]
        .find("\n                    HorizontalLayout {")
        .map(|n| start + n)
        .expect("the tab label layout must follow the drag-back TouchArea");
    let block = &region_src[start..end];

    assert!(
        block.contains("EditorActions.panel-drag-started(root.panel-id)"),
        "the drag-back gesture must arm using this floating window's own panel-id"
    );
    assert!(
        block.contains("EditorActions.panel-drag-moved(")
            && block.contains("EditorActions.panel-drag-dropped("),
        "the drag-back gesture must stream moved/dropped like the docked tab strip"
    );
    assert!(
        block.contains("EditorBridge.panel-drag-panel-id == root.panel-id"),
        "moved/dropped must only fire while THIS panel is the one being dragged"
    );
}

/// INVARIANT (finding E26): a floating window's TouchArea naturally reports
/// points relative to ITS OWN window, but MAIN's drop-zone hit-test expects
/// MAIN-window-relative coordinates. The panel-drag-moved/dropped handlers run
/// once per window, so they must translate through the two windows' screen
/// positions rather than using the raw point they were handed (unlike every
/// other panel action, whose arguments are window-independent).
#[test]
fn floating_panel_drag_coordinates_are_translated_before_forwarding() {
    let surface_src = include_str!("../../app/action_surface.rs");

    assert!(
        surface_src.contains("fn floating_point_to_main_window("),
        "action_surface.rs must define a floating-to-main coordinate translator"
    );
    let translator_start = surface_src
        .find("fn floating_point_to_main_window(")
        .unwrap();
    let translator_body = &surface_src[translator_start..];
    assert!(
        translator_body.contains("floating.window().position()")
            && translator_body.contains("main.window().position()"),
        "the translator must diff the two windows' OS screen positions"
    );
    // MAIN's own points are already in MAIN's space, so only a floating surface
    // may translate; a blanket translation would double-offset the docked drag.
    let handle_start = surface_src
        .find("fn point_to_main_window(")
        .expect("the surface handle must expose the per-window translation");
    let handle_body = &surface_src[handle_start..translator_start];
    assert!(
        handle_body.contains("Self::Main(_) => (x, y),")
            && handle_body.contains("floating_point_to_main_window(&floating, main, x, y)"),
        "point_to_main_window must pass MAIN's points through and translate a float's"
    );

    // Both coordinate-carrying drag callbacks must route through it; every
    // other installed callback takes its arguments unchanged.
    let drag_src = include_str!("../../app/dock_actions/drag.rs");
    for callback in ["on_panel_drag_moved", "on_panel_drag_dropped"] {
        let start = drag_src
            .find(&format!("actions.{callback}("))
            .unwrap_or_else(|| panic!("drag.rs must install `{callback}`"));
        let end = drag_src[start + 1..]
            .find("\n    actions.on_")
            .map(|n| start + 1 + n)
            .unwrap_or(drag_src.len());
        assert!(
            drag_src[start..end]
                .contains("let (x, y) = handle.point_to_main_window(&window, x, y);"),
            "`{callback}` must translate its point into MAIN's space before the hit-test"
        );
    }

    // The drag-armed flag/panel-id must also land on the firing window's OWN
    // bridge (a separate global instance from MAIN's), since that window's tab
    // re-checks them on every subsequent move.
    let started_start = drag_src
        .find("actions.on_panel_drag_started(")
        .expect("drag.rs must install on_panel_drag_started");
    let started_end = drag_src[started_start + 1..]
        .find("\n    actions.on_")
        .map(|n| started_start + 1 + n)
        .unwrap_or(drag_src.len());
    assert!(
        drag_src[started_start..started_end].contains("handle.arm_panel_drag(&panel);"),
        "on_panel_drag_started must arm the drag on the window that fired it"
    );
    let arm_start = surface_src
        .find("fn arm_panel_drag_on(")
        .expect("action_surface.rs must own the per-window drag arming");
    assert!(
        surface_src[arm_start..].contains("bridge.set_panel_drag_active(true)")
            && surface_src[arm_start..].contains("bridge.set_panel_drag_panel_id(panel.clone())"),
        "arming must set panel-drag-active/panel-drag-panel-id on that window's own bridge"
    );
}

/// INVARIANT (finding E19, upgraded by N3): every panel-tab drag legitimately
/// claims the shared tooltip bubble (it is the tab's own "Drag to dock <Panel>"
/// tooltip). If the drag ends by floating the tab, that leaf/bubble instance is
/// torn down mid-claim and its `changed shown` hide transition never fires, so
/// the claim -- and the chip it painted -- would otherwise persist forever
/// wherever the pointer last was (including over the live Game View during
/// Play). `clear_panel_drag` runs at the end of every drag (dock, float, or
/// cancel) on MAIN and every floating window, so clearing the tooltip claim
/// there is the one fix point that covers all of them.
#[test]
fn clear_panel_drag_clears_stale_tooltip_claim() {
    let surface_sync_src = include_str!("../../app/surface_sync.rs");
    let start = surface_sync_src
        .find("pub(super) fn clear_panel_drag(")
        .expect("clear_panel_drag must exist");
    let end = surface_sync_src[start..]
        .find("\npub(super) fn ")
        .map(|n| start + n)
        .unwrap_or(surface_sync_src.len());
    let body = &surface_sync_src[start..end];

    assert!(
        body.contains("let reset_tooltip = |tooltips: &Tooltips<'_>| {"),
        "clear_panel_drag must clear the tooltip state through one closure applied to every window"
    );
    for setter in [
        "set_tooltip_text(SharedString::new())",
        "set_tooltip_x(0.0)",
        "set_tooltip_y(0.0)",
    ] {
        assert!(
            body.contains(setter),
            "clear_panel_drag's reset closure must clear the stale tooltip claim: `{setter}`"
        );
    }
    // Clearing the text alone loses a race with the dying bubble's 150ms
    // refresh timer: the tab still holds the current claim and its `shown`
    // never flips, so the timer re-publishes the text right after the reset
    // and THEN the tab dies (observed live floating the solo Inspector tab).
    // Invalidating the claim stops that timer -- its `running` condition
    // requires holding the current claim -- so the re-publish never fires.
    assert!(
        body.contains("set_tooltip_claim(tooltips.get_tooltip_claim() + 1)"),
        "clear_panel_drag must invalidate the tooltip claim, not just clear the text"
    );
    assert!(
        body.contains("floating_windows.for_each(|floating| {"),
        "the tooltip clear must run on every floating window too, not just MAIN"
    );
}

/// INVARIANT (finding E19's cancel path): a compositor-cancelled grab
/// (PointerEventKind.cancel -- a popup or system gesture steals the pointer
/// mid-drag) never delivers a drop, so it needs its own route into the one
/// shared `clear_panel_drag` reset. A bare local `panel-drag-active = false`
/// write in the cancel branch clears only THAT window's bridge instance: a
/// drag cancelled in a floating window would leave MAIN's overlay painted and
/// every main-window tab tooltip suppressed, and the next surface sync would
/// re-poison the floating bridge from MAIN's stale value.
#[test]
fn cancelled_panel_drags_funnel_through_clear_panel_drag() {
    let bridge_src = super::bridge_ui_source();
    let region_src = super::dock_region_ui_source();
    let drag_src = include_str!("../../app/dock_actions/drag.rs");

    assert!(
        bridge_src.contains("callback panel-drag-cancelled();"),
        "bridge.slint must declare the cancel funnel alongside started/moved/dropped"
    );
    assert!(
        !region_src.contains("EditorBridge.panel-drag-active = false"),
        "no cancel branch may write panel-drag-active on its LOCAL bridge; it must \
         invoke panel-drag-cancelled() so the Rust reset clears every surface"
    );
    assert_eq!(
        region_src
            .matches("EditorActions.panel-drag-cancelled();")
            .count(),
        2,
        "both drag sources (DockLeaf's tab and the floating drag-back tab) must \
         funnel their cancel branch through panel-drag-cancelled()"
    );

    let start = drag_src
        .find("actions.on_panel_drag_cancelled({")
        .expect("drag.rs must wire the cancel funnel");
    let end = drag_src[start + 1..]
        .find("actions.on_")
        .map(|n| start + 1 + n)
        .unwrap_or(drag_src.len());
    assert!(
        drag_src[start..end].contains("clear_panel_drag(&window, context.ui().floating_windows())"),
        "the cancel handler must route into the same clear_panel_drag reset the \
         dropped path uses"
    );
}

/// INVARIANT (finding E24): a panel body that switches between an empty state
/// and non-empty content via `if` cannot get its size from a VerticalLayout --
/// BOTH
/// layout shapes fail. A conditional (`if`) direct layout child never receives
/// its stretch height (Slint solves the layout without the conditional's
/// subtree), and hosting the conditionals inside a layout-sized stretchy
/// Rectangle collapses their `height: 100%` to 0px, because parent-relative
/// height bindings against a layout-managed element resolve before the layout
/// is sized (region.slint's PanelBody note; found live TWICE: first the Tasks
/// list below the panel's bottom edge, then -- with the stretchy-host shape --
/// a 0-tall empty state centered in the overflowing host with the footer
/// pushed offscreen). The body must instead be an UNCONDITIONAL host with
/// CONCRETE geometry bindings off root (asset_preview.slint's preview-cell
/// pattern), inside which each variant's `width/height: 100%` resolves against
/// real bindings. The whole suite was green with both broken layouts, so only
/// this structural pin keeps a future "simplification" from reverting it.
#[test]
fn conditional_panel_bodies_keep_an_unconditional_stretchy_host() {
    // Strip line comments and collapse all whitespace so the assertion pins
    // structure, not formatting.
    fn normalized(src: &str) -> String {
        src.lines()
            .map(|line| line.split("//").next().unwrap_or(line))
            .collect::<Vec<_>>()
            .join(" ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    }

    for (name, src, non_empty_body, empty_message, body_height) in [
        (
            "panels/tasks.slint",
            include_str!("../../../ui/panels/tasks.slint"),
            "tasks-list := ListView",
            "No queued tasks",
            // Tasks only reserves the bottom strip while jobs exist.
            "Math.max(0px, root.height - Theme.row-height - (root.rows.length > 0 ? Theme.toolbar-height : 0px))",
        ),
        (
            "panels/debugger.slint",
            include_str!("../../../ui/panels/debugger.slint"),
            "Rectangle",
            "No runtime diagnostics",
            "Math.max(0px, root.height - Theme.row-height)",
        ),
    ] {
        let flat = normalized(src);
        let host = format!(
            "body := Rectangle {{ \
             x: 0; y: Theme.row-height; width: root.width; \
             height: {body_height}; \
             if root.rows.length == 0: PanelEmptyState {{ \
             width: 100%; height: 100%; message: \"{empty_message}\"; }} \
             if root.rows.length > 0: {non_empty_body} {{ \
             width: 100%; height: 100%;"
        );
        assert!(
            flat.contains(&host),
            "{name}: the empty-state/content conditionals must sit inside an \
             unconditional body host with concrete geometry off root \
             (finding E24); expected structure:\n{host}"
        );
        // Both broken shapes relied on layout stretch to size the body; any
        // vertical-stretch in these panels means the solver is back in charge
        // of the body height.
        assert!(
            !flat.contains("vertical-stretch"),
            "{name}: the panel body must be sized by concrete bindings, not \
             layout stretch (finding E24) -- a conditional direct layout child \
             never receives stretch height, and a layout-sized host collapses \
             its children's `height: 100%` to 0px"
        );
    }

    let debugger_flat = normalized(include_str!("../../../ui/panels/debugger.slint"));
    assert!(
        debugger_flat.contains(
            "debugger-list := ListView { y: Theme.row-height; width: 100%; \
             height: Math.max(0px, parent.height - Theme.row-height);"
        ),
        "panels/debugger.slint: the non-empty body wrapper must size its diagnostics \
         list from the concrete wrapper height"
    );

    // The Tasks footer only stays visible because it is pinned to the bottom
    // edge with the same concrete math; a layout would push it offscreen the
    // moment the body overflows.
    let tasks_flat = normalized(include_str!("../../../ui/panels/tasks.slint"));
    assert!(
        tasks_flat.contains("visible: root.rows.length > 0; x: 0; y: root.height - Theme.toolbar-height; width: root.width; height: Theme.toolbar-height;"),
        "panels/tasks.slint: the Clear-finished footer must be pinned to the \
         bottom edge with concrete bindings and hidden when no tasks exist (finding E24)"
    );
}
