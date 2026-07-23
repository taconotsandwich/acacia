#[test]
fn game_view_input_surface_covers_rendered_frame() {
    let game_view_src = include_str!("../../../ui/panels/game_view.slint");
    let touch = game_view_src
        .find("TouchArea {")
        .expect("Game View must declare a pointer input TouchArea");
    let tail = &game_view_src[touch..];

    assert!(
            tail.contains("width: 100%;") && tail.contains("height: 100%;"),
            "Game View pointer input must cover the rendered frame so runtime UI hit-testing uses the same area the player sees"
        );
}

/// INVARIANT: the playback transport is a compact overlay pill floating over
/// the render surfaces, not a full-window strip. The user reported the editor
/// had "too much space"; the worst offender was an otherwise-empty 26px band
/// spanning the whole window just to right-align three buttons. The fix deletes
/// the band and moves the Play/Pause/Step cluster into a shared
/// `TransportCluster` pill (ui/transport.slint) that overlays the World View and
/// Game View at their top-right corner, reusing the exact chrome of the World
/// View tool pill (Theme.header-bg fill, 1px Theme.border, 4px radius, 2px
/// padding, 1px segment spacing). This pins that new reality: the pill exists
/// with the shared chrome, carries exactly the three ToolButton segments, and is
/// overlaid top-right in both render panels.
///
/// The chrome checks are scoped to the TransportCluster component body (bounded
/// by the next export — ViewportPanel — in the joined source) so an unrelated
/// pill elsewhere in the join can't mask a regression here.
#[test]
fn transport_cluster_has_no_enclosing_box() {
    let src = super::transport_ui_source();

    // The shared pill component, bounded to its own body: the next export in the
    // join is the ViewportPanel that instantiates it.
    let comp_start = src
        .find("export component TransportCluster inherits Rectangle {")
        .expect("the shared TransportCluster pill must exist in transport.slint");
    let comp_end = src[comp_start..]
        .find("export component ViewportPanel")
        .map(|n| comp_start + n)
        .expect("transport.slint must precede viewport.slint in the joined source");
    let pill = &src[comp_start..comp_end];

    // The pill reuses the World View tool-pill chrome verbatim.
    for chrome in [
        "background: Theme.header-bg;",
        "border-radius: 4px;",
        "border-width: 1px;",
        "border-color: Theme.border;",
        "cluster := HorizontalLayout {",
        "padding: 2px;",
        "spacing: 1px;",
    ] {
        assert!(
            pill.contains(chrome),
            "the transport pill must reuse the viewport pill idiom: `{chrome}`"
        );
    }
    // Exactly the three transport segments, each a ToolButton drawing its own
    // idle/hover/active chrome (no per-segment wrapping box).
    assert_eq!(
        pill.matches("ToolButton {").count(),
        3,
        "the transport pill must hold exactly three ToolButton segments (Play/Stop, Pause, Step)"
    );

    // The pill overlays BOTH render surfaces, pinned to the top-right corner
    // (mirroring the World View tool pill anchored top-left at 8,8). The
    // component header ("TransportCluster inherits ...") and the panel imports
    // ("{ TransportCluster }") are not instantiations, so the count is exactly
    // the two panel overlays.
    assert_eq!(
        src.matches("TransportCluster {").count(),
        2,
        "TransportCluster must be instantiated once in viewport.slint and once in game_view.slint"
    );
    assert_eq!(
        src.matches("x: parent.width - self.width - 8px;").count(),
        2,
        "each transport overlay must be pinned to the render surface's top-right corner"
    );
}

/// INVARIANT: transport menu items and buttons must read the explicit
/// capabilities produced from `PlaySessionState`, not re-derive actions from
/// broad `is-playing` / `is-paused` booleans. Transitional states such as
/// Starting, Stepping, and Stopping must show the exact backend commands that
/// can run.
#[test]
fn transport_chrome_uses_play_capability_properties() {
    for (name, src) in [
        ("main.slint", super::main_ui_source()),
        ("region.slint", super::dock_region_ui_source()),
        // The actual transport buttons now live in the shared pill; assert the
        // fine-grained gating on the buttons themselves, not only the menus.
        ("transport.slint", super::transport_ui_source()),
    ] {
        for required in [
            "EditorBridge.can-stop-play",
            "EditorBridge.can-enter-play",
            "EditorBridge.can-pause-play",
            "EditorBridge.can-step-frame",
        ] {
            assert!(
                src.contains(required),
                "{name}: transport chrome must bind to `{required}`"
            );
        }
        for forbidden in [
            "enabled: EditorBridge.is-playing || !EditorBridge.is-building",
            "enabled: EditorBridge.is-playing;",
            "enabled: EditorBridge.is-playing && EditorBridge.is-paused",
        ] {
            assert!(
                !src.contains(forbidden),
                "{name}: transport chrome must not use the old coarse gate `{forbidden}`"
            );
        }
    }
    assert!(
        super::main_ui_source()
            .contains("EditorBridge.is-playing ? EditorBridge.play-state-label : \"\""),
        "main.slint status bar must show the exact play-state label while play mode is active"
    );
}

/// INVARIANT: the Debugger header reports the exact play state label exported
/// by Rust. It must not collapse Starting/Stepping/Stopping/Failed into a
/// generic running/paused text derived from two booleans.
#[test]
fn debugger_header_uses_exact_play_state_label() {
    let debugger_src = include_str!("../../../ui/panels/debugger.slint");
    let region_src = super::dock_region_ui_source();
    assert!(
        debugger_src.contains("play-state-label"),
        "DebuggerPanel must expose the exact play-state label"
    );
    assert!(
        debugger_src.contains("\"Play session: \" + root.play-state-label"),
        "DebuggerPanel header must render the exact play-state label"
    );
    assert!(
        !debugger_src.contains("Play session running")
            && !debugger_src.contains("Play session paused"),
        "DebuggerPanel must not synthesize generic running/paused labels"
    );
    assert!(
        region_src.contains("play-state-label: EditorBridge.play-state-label;"),
        "PanelBody must feed the bridge's exact play-state label into DebuggerPanel"
    );
}

/// INVARIANT: a DockLeaf draws NO outline of its own. The user reported
/// "multiple parallel gray lines" between adjacent panels: each leaf used to
/// stamp a 1px border on all four sides, so two leaves flanking a gutter showed
/// two leaf borders PLUS the splitter's 2px rest stripe — up to four lines in
/// the 4px gap. The fix drops the leaf's border-width/color/radius entirely;
/// the single hairline between panels is now only the splitter rest stripe
/// (guarded by `splitter_rest_stripe_is_single_line`). This asserts the leaf
/// root declares no resting border so a future edit can't reintroduce the
/// doubled lines.
///
/// The match is scoped to the DockLeaf root block (its `background:
/// Theme.panel-bg;` line up to the first child `Rectangle {`) so unrelated,
/// legitimate borders elsewhere in the file — the dock-out icon's hover button
/// radius and the transient drop-highlight overlays — don't trip the guard.
#[test]
fn dock_leaf_has_no_self_border() {
    let region_src = super::dock_region_ui_source();
    let leaf_marker = "export component DockLeaf inherits Rectangle {";
    let start = region_src
        .find(leaf_marker)
        .expect("DockLeaf component must exist");
    // The leaf root's own properties run from the component header to its first
    // child element (the tab-strip `Rectangle {`). Borders are only declared in
    // that header region; everything after is child chrome.
    let after_header = &region_src[start + leaf_marker.len()..];
    let body_start = after_header
        .find("Rectangle {")
        .expect("DockLeaf must contain a child Rectangle (the tab strip)");
    let root_block = &after_header[..body_start];
    assert!(
        root_block.contains("background: Theme.panel-bg;"),
        "sanity: the captured DockLeaf root block should hold its background"
    );
    for forbidden in ["border-width", "border-color", "border-radius"] {
        assert!(
            !root_block.contains(forbidden),
            "DockLeaf root must not declare `{forbidden}`: leaves draw no self-\
                 outline, or adjacent panels stack doubled gray lines along the gutter"
        );
    }
}

/// INVARIANT: the splitter's RESTING separator is exactly one 1px hairline in
/// `Theme.border` — the sole line shown between two adjacent panels. The active
/// (hover/drag) affordance still swells to 4px accent with grip dots; that is
/// deliberately unchanged. This guards the rest dimensions against drifting back
/// to the old 2px stripe (which, stacked against the former leaf borders, read as
/// a thick smudge of gray lines) and against the rest color losing `Theme.border`.
#[test]
fn splitter_rest_stripe_is_single_line() {
    let region_src = super::dock_region_ui_source();
    // The rest/active stripe is the SplitHandle child whose size ternaries pick
    // 1px at rest and 4px when active, colored border-at-rest / accent-when-active.
    assert!(
        region_src.contains("width: sp.vertical ? (root.active ? 4px : 1px) : parent.width;"),
        "splitter rest stripe width must be 1px (active 4px) on the vertical axis"
    );
    assert!(
        region_src.contains("height: sp.vertical ? parent.height : (root.active ? 4px : 1px);"),
        "splitter rest stripe height must be 1px (active 4px) on the horizontal axis"
    );
    assert!(
        region_src.contains("background: root.active ? Theme.accent : Theme.border;"),
        "splitter rest stripe must paint Theme.border at rest (Theme.accent when active)"
    );
    // Belt-and-suspenders: the old 2px rest size must be gone from the stripe.
    assert!(
        !region_src.contains("(root.active ? 4px : 2px)"),
        "the old 2px splitter rest stripe must be replaced by the 1px hairline"
    );
}

/// INVARIANT: panel re-docking is drag-based, not button-based. The user asked
/// for "drag focus instead of button based"; the per-tab dock-out icon (and its
/// `dock-out-panel` callback) were removed in favor of a hand-rolled tab drag.
/// This asserts the button and its callback are gone from the UI and the Rust
/// wiring so a regression can't quietly reintroduce the old affordance. The
/// `dock-floating-panel` fallback (the floating-window header's dock-back button
/// and the Window menu) deliberately stays.
#[test]
fn dock_out_button_and_callback_are_removed() {
    let region_src = super::dock_region_ui_source();
    let bridge_src = super::bridge_ui_source();
    let main_src = include_str!("../../main.rs");

    assert!(
        !region_src.contains("dock-out-panel"),
        "the per-tab dock-out button (dock-out-panel) must be removed from region.slint"
    );
    assert!(
        !region_src.contains("Dock out "),
        "the dock-out tooltip must be gone with the button"
    );
    assert!(
        !bridge_src.contains("callback dock-out-panel"),
        "the dock-out-panel callback must be removed from the bridge"
    );
    // Match the call-site patterns. The needles are assembled at runtime from
    // fragments so this assertion's own source (scanned via include_str! of
    // main.rs) does not contain the contiguous string it searches for.
    let handler_needle = format!("bridge.on_{}", "dock_out_panel");
    let forwarder_needle = format!("forward1!(on_{}", "dock_out_panel");
    assert!(
        !main_src.contains(&handler_needle),
        "the dock-out-panel handler registration must be removed from main.rs"
    );
    assert!(
        !main_src.contains(&forwarder_needle),
        "the dock-out-panel floating forwarder must be removed from main.rs"
    );
    // The floating-window dock-back fallback survives.
    assert!(
        region_src.contains("EditorActions.dock-floating-panel(root.panel-id)"),
        "the floating-window header must keep its dock-floating-panel button"
    );
}

/// INVARIANT: the per-tab drag is a hand-rolled TouchArea, and the panel-tab
/// drag mime ("application/x-acacia-panel") is gone from the ENTIRE codebase.
/// Slint's DragArea has no move stream / avatar / pre-release hover feedback, so
/// the Unity-style drag-dock is streamed through a TouchArea's synchronous
/// `moved`/`pointer-event` (mirroring the hierarchy reparent drag). The asset
/// drag marker ("application/x-acacia-asset", used by hierarchy/inspector/assets
/// through the shell-side payload helpers since Slint 1.17) must stay untouched.
#[test]
fn panel_tab_drag_is_touch_area_with_no_mime() {
    let region_src = super::dock_region_ui_source();
    let bridge_src = super::bridge_ui_source();

    // The tab strip's per-tab loop is a Rectangle hosting a TouchArea (not a
    // DragArea), firing the hand-rolled drag callbacks.
    assert!(
        region_src.contains("for tab[ti] in leaf.tabs: Rectangle {"),
        "the per-tab control must be a plain Rectangle (drag handled by an inner TouchArea)"
    );
    assert!(
        region_src.contains("EditorActions.panel-drag-started(tab.panel-id)")
            && region_src.contains("EditorActions.panel-drag-moved(")
            && region_src.contains("EditorActions.panel-drag-dropped("),
        "the tab TouchArea must fire panel-drag-started/moved/dropped"
    );
    // The tab still selects below the drag threshold.
    assert!(
        region_src.contains("EditorActions.select-tab(root.leaf-index, ti)"),
        "a sub-threshold tab release must still select the tab"
    );
    let tab_loop_start = region_src
        .find("for tab[ti] in leaf.tabs: Rectangle {")
        .expect("the per-tab loop must exist");
    let tab_loop_block = &region_src[tab_loop_start..];
    let label_pos = tab_loop_block
        .find("label := Text")
        .expect("the tab label must exist");
    let touch_pos = tab_loop_block
        .find("tab-touch := TouchArea {")
        .expect("the tab hit target must exist");
    assert!(
        touch_pos > label_pos,
        "the tab TouchArea must be declared after the label so it stays topmost"
    );
    let tab_touch_start = region_src
        .find("tab-touch := TouchArea {")
        .expect("the per-tab TouchArea must exist");
    let tab_touch_block = &region_src[tab_touch_start..];
    let tab_touch_end = tab_touch_block
        .find("TooltipBubble")
        .expect("the tab tooltip follows the hit target");
    let tab_touch_block = &tab_touch_block[..tab_touch_end];
    for needle in ["x: 0;", "y: 0;", "width: 100%;", "height: 100%;"] {
        assert!(
            tab_touch_block.contains(needle),
            "the tab TouchArea must fill the visible tab hit target: `{needle}`"
        );
    }

    // The panel mime is gone from every UI source; the asset mime stays.
    for (name, src) in [
        ("region.slint", region_src),
        ("bridge.slint", bridge_src),
        ("assets.slint", super::assets_ui_source()),
        ("hierarchy.slint", super::hierarchy_ui_source()),
        ("inspector.slint", super::inspector_ui_source()),
        ("main.slint", super::main_ui_source()),
    ] {
        assert!(
            !src.contains("application/x-acacia-panel"),
            "{name} must not reference the removed panel-drag mime"
        );
    }
    // The asset-drag marker is untouched. Since Slint 1.17 made drag payloads
    // opaque `data-transfer` values, the marker lives host-side (the payload
    // helpers in asset_actions/world.rs) and the hierarchy drop target gates
    // on it through the bridge's `asset-drag-id` check.
    assert!(
        include_str!("../asset_actions/world.rs").contains("application/x-acacia-asset"),
        "the asset-drag marker must remain in the shell-side payload helpers"
    );
    assert!(
        super::hierarchy_ui_source().contains("EditorActions.asset-drag-id"),
        "the hierarchy drop target must gate on the shell-side asset-drag check"
    );
}
