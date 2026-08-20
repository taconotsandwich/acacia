/// INVARIANT: the dock-area origin is reported from a FRESH
/// `absolute-position` read at the instant a tab drag arms (region.slint),
/// never from an init-time or `changed absolute-position` push in
/// main.slint. `absolute-position` is not reactive to layout moves, so a
/// one-shot report goes stale (pre-layout zero) and shifts every drag
/// hit-test and zone preview by the height of the chrome above the dock —
/// live symptom: a toolbar-strip drop split the top leaf instead of
/// floating, and previews drew 30px above the leaves.
#[test]
fn dock_area_origin_is_reported_at_drag_arm() {
    let region_src = super::dock_region_ui_source();
    let arm = region_src
        .find("EditorActions.panel-drag-started(")
        .expect("the tab drag-arm site must exist in region.slint");
    let report = region_src[..arm]
        .rfind("EditorActions.dock-area-origin(")
        .expect("the drag-arm site must report a fresh dock-area origin first");
    assert!(
        region_src[report..arm].contains("root.absolute-position.x - root.leaf.x")
            && region_src[report..arm].contains("root.absolute-position.y - root.leaf.y"),
        "the origin must be the leaf's fresh window position minus its solved area rect"
    );

    let main_src = super::main_ui_source();
    assert!(
        !main_src.contains("EditorActions.dock-area-origin("),
        "main.slint must not push the dock-area origin (such reports go stale)"
    );
}

/// INVARIANT: a single window-root TooltipLayer paints tooltips above all
/// chrome in every OS window. Inline TooltipBubble rectangles were clipped by
/// `clip: true` ancestors and out-stacked by declaration order, so the painter
/// must live LAST in each window root — after the panel-drag overlay in
/// MainWindow, and inside FloatingPanelWindow.
#[test]
fn tooltip_layer_present_in_both_windows_after_drag_overlay() {
    let main_src = include_str!("../../../ui/main.slint");
    let workspace_src = include_str!("../../../ui/editor_workspace.slint");
    let floating_src = include_str!("../../../ui/dock/floating_window.slint");

    // MainWindow owns EditorWorkspace, which contains the drag overlay, then
    // declares TooltipLayer as a later root child.
    workspace_src
        .find("if EditorBridge.panel-drag-active:")
        .expect("the panel-drag overlay must exist in main.slint");
    let workspace = main_src
        .find("root-scope := EditorWorkspace {")
        .expect("main.slint must instantiate EditorWorkspace");
    let layer = main_src
        .find("TooltipLayer {")
        .expect("main.slint must instantiate a TooltipLayer");
    assert!(
        layer > workspace,
        "the TooltipLayer must be declared after the workspace containing the panel-drag overlay"
    );
    assert!(
        main_src.contains("if Tooltips.tooltip-text != \"\": TooltipLayer {"),
        "main.slint must gate the TooltipLayer on non-empty tooltip text"
    );

    // FloatingPanelWindow carries its own verbatim-duplicate TooltipLayer.
    assert!(
        floating_src.contains("if Tooltips.tooltip-text != \"\": TooltipLayer {"),
        "region.slint's FloatingPanelWindow must instantiate a gated TooltipLayer"
    );
}

/// INVARIANT: TooltipBubble is now an invisible reporter — no fill/border, just
/// a `changed shown` handler that publishes its text + absolute position to the
/// Tooltips globals. The painting moved to TooltipLayer.
#[test]
fn tooltip_bubble_is_invisible_reporter() {
    let tooltip_src = include_str!("../../../ui/tooltip.slint");
    let start = tooltip_src
        .find("export component TooltipBubble")
        .expect("TooltipBubble must exist in tooltip.slint");
    let rest = &tooltip_src[start..];
    let end = rest
        .find("\nexport component")
        .map(|n| start + n)
        .expect("TooltipBubble must be followed by another export");
    let bubble = &tooltip_src[start..end];

    assert!(
        !bubble.contains("background:"),
        "the TooltipBubble reporter must not paint a fill (it reports, the layer paints)"
    );
    assert!(
        !bubble.contains("border-width:"),
        "the TooltipBubble reporter must not paint a border"
    );
    assert!(
        bubble.contains("changed shown =>"),
        "the TooltipBubble reporter must publish through a `changed shown` handler"
    );
    assert!(
        bubble.contains("changed text =>"),
        "the TooltipBubble reporter must republish when dynamic tooltip text changes while hovered"
    );
    assert!(
        bubble.contains("Tooltips.tooltip-text = root.text")
            && bubble.contains("self.absolute-position.x")
            && bubble.contains("Tooltips.tooltip-claim == root.my-claim"),
        "the reporter must publish text + absolute position and guard the hide by claim"
    );

    // The painter (TooltipLayer) keeps the bubble fill the inline bubble had.
    assert!(
        tooltip_src.contains("export component TooltipLayer"),
        "tooltip.slint must export the TooltipLayer painter"
    );
    let layer_start = tooltip_src
        .find("export component TooltipLayer")
        .expect("TooltipLayer must exist");
    assert!(
        tooltip_src[layer_start..].contains("background: #050505ee"),
        "the TooltipLayer must paint the dark bubble fill (moved off TooltipBubble)"
    );
}

/// INVARIANT: the tooltip globals are DELIBERATELY NOT mirrored by
/// `copy_bridge_view_state`. Every Slint window owns its own Tooltips global
/// instance and its own TooltipLayer, so each window's reporters drive that
/// window's own bubble — mirroring would cross-publish a hover in one window to
/// every other window's overlay.
#[test]
fn tooltip_globals_not_view_synced() {
    let projection_src = include_str!("../../app/surface_projection.rs");
    let start = projection_src
        .find("fn copy_bridge_view_state")
        .expect("copy_bridge_view_state must exist");
    let body = &projection_src[start..];
    // Every other function in this file is `pub(super) fn` (not bare `fn`), so
    // that is the real next-declaration marker; a plain `\nfn ` search never
    // matches and silently falls through to end-of-file. That would let this
    // NEGATIVE assertion wrongly fail on a later, unrelated function's use of
    // the same setter names (e.g. `clear_panel_drag`'s own tooltip-claim
    // clear, finding E19 -- a different, legitimate use of these setters that
    // this test must not see at all).
    let end = body
        .find("\npub(super) fn ")
        .map(|n| start + n)
        .unwrap_or(projection_src.len());
    let body = &projection_src[start..end];
    // Needles assembled at runtime so this test's own source (scanned via
    // include_str! of surface_sync.rs) does not contain the contiguous strings.
    for setter in [
        format!("set_tooltip{}", "_text"),
        format!("set_tooltip{}", "_x"),
        format!("set_tooltip{}", "_y"),
        format!("set_tooltip{}", "_claim"),
    ] {
        assert!(
            !body.contains(&setter),
            "copy_bridge_view_state must NOT mirror per-window tooltip state: `{setter}`"
        );
    }
}

/// INVARIANT: popup-menu rows carry no tooltip. PopupWindow surfaces float ABOVE
/// the window-root TooltipLayer, so a popup row's bubble could never use it, and
/// repo policy bans popup-row tooltips. MenuActionRow lost its TooltipBubble and
/// its `tooltip` property, and no call site passes a `tooltip:` argument.
#[test]
fn menu_action_rows_have_no_tooltips() {
    let widgets_src = include_str!("../../../ui/widgets.slint");
    let start = widgets_src
        .find("export component MenuActionRow")
        .expect("MenuActionRow must exist in widgets.slint");
    let rest = &widgets_src[start..];
    let end = rest
        .find("\nexport component")
        .map(|n| start + n)
        .unwrap_or(widgets_src.len());
    let row = &widgets_src[start..end];
    assert!(
        !row.contains("TooltipBubble"),
        "MenuActionRow must not host a TooltipBubble (popups float above the overlay)"
    );
    assert!(
        !row.contains("tooltip"),
        "MenuActionRow must drop its tooltip property entirely"
    );

    // No call site passes a tooltip argument to a MenuActionRow. The tooltip
    // arguments lived only inside `MenuActionRow { … }` blocks; assert none
    // survive in the panels that instantiate menu rows.
    for (name, src) in [
        ("hierarchy.slint", super::hierarchy_ui_source()),
        ("assets.slint", super::assets_ui_source()),
        ("inspector.slint", super::inspector_ui_source()),
    ] {
        let mut depth = 0i32;
        let mut in_row = false;
        for line in src.lines() {
            if line.contains("MenuActionRow {") && !in_row {
                in_row = true;
                depth = 0;
            }
            if in_row {
                let trimmed = line.trim_start();
                assert!(
                    !trimmed.starts_with("tooltip:"),
                    "{name} must not pass a tooltip argument to a MenuActionRow"
                );
                depth += line.matches('{').count() as i32;
                depth -= line.matches('}').count() as i32;
                if depth <= 0 {
                    in_row = false;
                }
            }
        }
    }
}

// --- Toast queue (finding X1) ------------------------------------------------
