#[test]
fn play_controls_are_not_render_package_gated_in_every_surface() {
    for (label, source) in [
        ("main.slint", super::main_ui_source()),
        ("dock/region.slint", super::dock_region_ui_source()),
    ] {
        let play_pos = source
            .find("title: EditorBridge.is-playing ? \"Stop\" : \"Play\";")
            .unwrap_or_else(|| panic!("{label}: Play menu item not found"));
        let play_item = &source[play_pos..];
        let handler_end = play_item
            .find("MenuItem {\n                title: \"Pause\";")
            .unwrap_or_else(|| panic!("{label}: Play menu item block not bounded"));
        let play_item = &play_item[..handler_end];
        assert!(
            !play_item.contains("EditorBridge.can-use-render-view-mode"),
            "{label}: entering Play must not be gated on acacia-rendering; server/headless projects still run"
        );
    }

    let transport = super::transport_ui_source();
    let cluster_pos = transport
        .find("cluster := HorizontalLayout")
        .expect("transport.slint: transport cluster not found");
    let cluster = &transport[cluster_pos..];
    let cluster_end = cluster
        .find("// Pause:")
        .expect("transport.slint: transport cluster Play button block not bounded");
    let cluster_play = &cluster[..cluster_end];
    assert!(
        !cluster_play.contains("can-use-render-view-mode"),
        "transport.slint: the transport Play button must not be gated on acacia-rendering"
    );
}

/// INVARIANT (finding X4): `absolute-position` is not reactive to ancestor
/// layout moves, so a one-shot `changed`-handler read goes stale the moment a
/// dock reflow, panel resize, or tab reorder shifts a held-open bubble out
/// from under the point already painted. `TooltipBubble` must self-heal via a
/// live-refresh Timer that re-publishes a FRESH `absolute-position` on an
/// interval, guarded so only the current claim holder can still be running.
#[test]
fn tooltip_bubble_self_heals_via_refresh_timer() {
    let tooltip_src = include_str!("../../../ui/tooltip.slint");
    let start = tooltip_src
        .find("export component TooltipBubble")
        .expect("TooltipBubble must exist");
    let end = tooltip_src[start..]
        .find("\nexport component")
        .map(|n| start + n)
        .expect("TooltipBubble must be followed by another export");
    let bubble = &tooltip_src[start..end];

    let timer_start = bubble
        .find("Timer {")
        .expect("TooltipBubble must host a refresh Timer");
    let timer = &bubble[timer_start..];
    assert!(
        timer.contains(
            "running: root.shown && root.text != \"\" && Tooltips.tooltip-claim == root.my-claim"
        ),
        "the refresh timer must only run while THIS reporter still holds the live claim"
    );
    assert!(
        timer.contains("triggered =>") && timer.contains("root.publish()"),
        "the timer must republish a fresh absolute-position read on every tick"
    );

    // Both the `changed` handlers and the timer share one publish path, so a
    // fresh absolute-position read is never duplicated ad hoc.
    assert_eq!(
        bubble.matches("root.publish()").count(),
        3,
        "publish() must be called from changed-shown, changed-text, and the refresh timer"
    );
}

/// INVARIANT (finding N16): a tooltip bubble must carry a visible caret back to
/// the control that raised it, so a mispositioned/stale bubble (finding X4) is
/// at least traceable to its claimed anchor instead of floating free. The
/// caret's side must follow the same `tooltip-below` flag the reporter
/// publishes, and its x must be clamped into the bubble's own local bounds so
/// an edge-clamped bubble still gets a caret pointing back toward the anchor.
#[test]
fn tooltip_layer_draws_an_anchor_caret() {
    let tooltip_src = include_str!("../../../ui/tooltip.slint");

    assert!(
        tooltip_src.contains("in-out property <length> tooltip-anchor-x;")
            && tooltip_src.contains("in-out property <bool> tooltip-below"),
        "the Tooltips global must carry the reporter's anchor center + side alongside tooltip-x/y"
    );

    let layer_start = tooltip_src
        .find("export component TooltipLayer")
        .expect("TooltipLayer must exist");
    let layer = &tooltip_src[layer_start..];
    assert!(
        layer.contains("commands: Tooltips.tooltip-below"),
        "the caret's path commands must switch on tooltip-below"
    );
    assert!(
        layer.contains("clamp(Tooltips.tooltip-anchor-x - root.x, 6px, root.width - 6px)"),
        "the caret must clamp into the bubble's own local bounds so it never draws outside it"
    );
}

/// INVARIANT (finding E19/X4 teardown class): a reporter destroyed while shown
/// never runs its `changed shown` hide, and it can even re-claim inside the
/// teardown dispatch after clear_panel_drag's reset -- found live when
/// floating the Inspector by its dock tab left "Drag to dock Inspector"
/// painted forever. Per-site `changed` guards cannot enumerate every teardown
/// path, so the always-alive TooltipLayer must clear the paint itself when the
/// publisher's heartbeat stops: every publish() bumps tooltip-heartbeat, and
/// the layer's watchdog clears text + invalidates the claim once a full tick
/// passes with no beat. The watchdog interval must fit at least two refresh
/// beats so a healthy publisher can never look dead.
#[test]
fn tooltip_layer_watchdog_clears_dead_publishers() {
    let tooltip_src = include_str!("../../../ui/tooltip.slint");

    assert!(
        tooltip_src.contains("in-out property <int> tooltip-heartbeat;"),
        "the Tooltips global must carry the publisher liveness beacon"
    );

    let bubble_start = tooltip_src
        .find("export component TooltipBubble")
        .expect("TooltipBubble must exist");
    let bubble_end = tooltip_src[bubble_start..]
        .find("\nexport component")
        .map(|n| bubble_start + n)
        .expect("TooltipBubble must be followed by another export");
    let bubble = &tooltip_src[bubble_start..bubble_end];
    let publish_start = bubble
        .find("function publish()")
        .expect("TooltipBubble must define publish()");
    let publish_end = publish_start
        + bubble[publish_start..]
            .find("\n    }")
            .expect("publish() body must close");
    assert!(
        bubble[publish_start..publish_end].contains("Tooltips.tooltip-heartbeat += 1;"),
        "every publish (show, text change, AND each refresh-timer tick) must beat \
         the heartbeat -- the watchdog treats a silent publisher as dead"
    );

    let layer_start = tooltip_src
        .find("export component TooltipLayer")
        .expect("TooltipLayer must exist");
    let layer = &tooltip_src[layer_start..];
    assert!(
        layer.contains("root.last-heartbeat = Tooltips.tooltip-heartbeat;")
            && layer.contains("init => {"),
        "the layer must baseline the show-time beat at init, or the first tick \
         would clear a tooltip younger than one interval"
    );
    let watchdog_start = layer
        .find("watchdog := Timer {")
        .expect("TooltipLayer must host the watchdog Timer");
    let watchdog = &layer[watchdog_start..];
    assert!(
        watchdog.contains("if (Tooltips.tooltip-heartbeat == root.last-heartbeat)"),
        "the watchdog must compare against the recorded baseline, not clear unconditionally"
    );
    let clear_pos = watchdog
        .find("Tooltips.tooltip-text = \"\";")
        .expect("the watchdog must clear the orphaned paint");
    let bump_pos = watchdog
        .find("Tooltips.tooltip-claim += 1;")
        .expect("the watchdog must invalidate the dead reporter's claim");
    let owner_clear_pos = watchdog
        .find("Tooltips.tooltip-owner = \"\";")
        .expect("the watchdog must clear the dead reporter's owner tag");
    assert!(
        bump_pos < owner_clear_pos && owner_clear_pos < clear_pos,
        "the claim bump must precede owner/text clearing so a stale my-claim \
         can never match and republish between the writes"
    );

    // 150ms refresh beats vs the watchdog tick: at least two beats must fit,
    // or scheduling jitter could starve a healthy publisher into looking dead.
    assert!(
        bubble.contains("interval: 150ms;") && watchdog.contains("interval: 450ms;"),
        "the watchdog interval must stay a comfortable multiple of the refresh \
         interval (update both together if either changes)"
    );
}

/// INVARIANT (finding X4): every scrolling row/tile view that hosts a
/// per-row/per-tile TooltipBubble
/// must clear the shared tooltip claim when its content set can change under a
/// live hover (scroll, recycle, or a row/tile being added or removed) -- a
/// delegate destroyed mid-hover never fires its own `changed shown` hide
/// transition, so the claim (and the bubble it painted) would otherwise stick.
///
/// A bare count of the `Tooltips.tooltip-text = "";` substring cannot
/// prove this: the exact same substring appears, unrelated, inside every
/// right-click context-menu handler in these panels (clearing the tooltip so
/// it does not linger over the native menu) -- deleting every real guard
/// still leaves those context-menu clears behind, satisfying a floor on the
/// substring alone. So this anchors on the guard's own handler instead
/// (`changed viewport-y => { ... }` for scroll motion, `changed item-count =>
/// { ... }` for asset-pane content changes, `changed
/// rows => { ... }` for wholesale model swaps under a stationary hover)
/// and only counts a clear that lands within a few lines of one of those
/// openers, mirroring how `list_views_have_a_wheel_scroll_workaround`
/// anchors on `scroll-event(event) => {` instead of a bare substring.
#[test]
fn per_row_tooltip_lists_clear_the_claim_on_content_change() {
    // Counts occurrences of `anchor` (a `changed <property> => {` handler
    // opener) whose body clears the shared tooltip claim within the next
    // `window_lines` lines. Bounded rather than requiring the clear on the
    // very next line so a guard body that does other bookkeeping first still
    // counts, while staying far short of reaching into an unrelated handler.
    fn guarded_content_change_count(src: &str, anchor: &str, window_lines: usize) -> usize {
        src.match_indices(anchor)
            .filter(|&(pos, _)| {
                let after = &src[pos + anchor.len()..];
                let window_end = after
                    .match_indices('\n')
                    .nth(window_lines)
                    .map(|(i, _)| i)
                    .unwrap_or(after.len());
                after[..window_end].contains("Tooltips.tooltip-text = \"\";")
            })
            .count()
    }

    for (name, src, guarded_lists) in [
        ("panels/hierarchy.slint", super::hierarchy_ui_source(), 4),
        (
            "panels/log.slint",
            include_str!("../../../ui/panels/log.slint"),
            2,
        ),
        (
            "panels/tasks.slint",
            include_str!("../../../ui/panels/tasks.slint"),
            2,
        ),
        ("panels/inspector.slint", super::inspector_ui_source(), 2),
        ("panels/assets.slint", super::assets_ui_source(), 4),
    ] {
        let guard_sites = [
            "changed viewport-y => {",
            "changed item-count => {",
            "changed rows => {",
        ]
        .iter()
        .map(|anchor| guarded_content_change_count(src, anchor, 10))
        .sum::<usize>();
        assert_eq!(
            guard_sites,
            guarded_lists,
            "{name}: expected exactly {guarded_lists} tooltip-claim scroll/content-change \
             guard(s) (a `changed viewport-y`/`changed item-count`/`changed rows` handler \
             that clears Tooltips.tooltip-text within {window_lines} lines), found \
             {guard_sites}",
            window_lines = 10,
        );
    }

    // The Tasks rows guard fires on a wholesale model swap (every jobs sync
    // builds a fresh ModelRc, tearing down all row delegates), where a hovered
    // Cancel button's dying bubble still holds the live claim: clearing the
    // text alone loses to its 150ms refresh timer (the E19 race), so this
    // guard must also invalidate the claim -- and it must stay gated on the
    // row bubble's own text so background job progress ticks cannot wipe an
    // unrelated tooltip elsewhere in the editor.
    let tasks_src = include_str!("../../../ui/panels/tasks.slint");
    let rows_guard_pos = tasks_src
        .find("changed rows => {")
        .expect("tasks.slint must guard its rows-model swaps (finding X4's job-finish path)");
    let rows_guard = &tasks_src[rows_guard_pos..(rows_guard_pos + 400).min(tasks_src.len())];
    assert!(
        rows_guard.contains("Tooltips.tooltip-text == \"Cancel task\""),
        "the tasks rows guard must gate on the row bubble's own text"
    );
    assert!(
        rows_guard.contains("Tooltips.tooltip-claim += 1;"),
        "the tasks rows guard must invalidate the tooltip claim, not just clear the text"
    );

    // debugger.slint/profiler.slint host no per-row TooltipBubble
    // today (their rows are plain Text with no hover-claimed bubble), so they
    // need no guard; asserting that here catches a future per-row tooltip
    // being added to one of them without its matching guard.
    for name in ["debugger.slint", "profiler.slint"] {
        let src = match name {
            "debugger.slint" => include_str!("../../../ui/panels/debugger.slint"),
            "profiler.slint" => include_str!("../../../ui/panels/profiler.slint"),
            _ => unreachable!(),
        };
        assert!(
            !src.contains("TooltipBubble"),
            "{name} now hosts a TooltipBubble -- it needs a scroll/content-change tooltip-\
             claim guard (finding X4) alongside it, matching the other panels"
        );
    }
}

#[test]
fn log_row_tooltip_invalidation_is_owned_and_revokes_the_live_claim() {
    let tooltip_src = include_str!("../../../ui/tooltip.slint");
    assert!(
        tooltip_src.contains("in-out property <string> tooltip-owner;")
            && tooltip_src.contains("in property <string> owner;")
            && tooltip_src.contains("Tooltips.tooltip-owner = root.owner;"),
        "TooltipBubble must publish a stable owner alongside its claim"
    );
    let bubble_start = tooltip_src
        .find("export component TooltipBubble")
        .expect("TooltipBubble must exist");
    let bubble_end = tooltip_src[bubble_start..]
        .find("\nexport component")
        .map(|offset| bubble_start + offset)
        .expect("TooltipBubble must be followed by another export");
    let bubble = &tooltip_src[bubble_start..bubble_end];
    assert_eq!(
        bubble.matches("Tooltips.tooltip-owner = \"\";").count(),
        1,
        "the current TooltipBubble claimant must clear its owner tag on hide"
    );

    let log_src = include_str!("../../../ui/panels/log.slint");
    assert!(
        log_src.contains("owner: \"log-row\";"),
        "every log-row TooltipBubble must publish the log-row owner tag"
    );

    for anchor in ["changed rows => {", "changed viewport-y => {"] {
        let start = log_src
            .find(anchor)
            .unwrap_or_else(|| panic!("log panel is missing `{anchor}`"));
        let guard = &log_src[start..(start + 400).min(log_src.len())];
        let owner_check = guard
            .find("Tooltips.tooltip-owner == \"log-row\"")
            .unwrap_or_else(|| panic!("`{anchor}` must gate on log-row ownership"));
        let claim_bump = guard
            .find("Tooltips.tooltip-claim += 1;")
            .unwrap_or_else(|| panic!("`{anchor}` must revoke the live claim"));
        let owner_clear = guard
            .find("Tooltips.tooltip-owner = \"\";")
            .unwrap_or_else(|| panic!("`{anchor}` must clear stale ownership"));
        let text_clear = guard
            .find("Tooltips.tooltip-text = \"\";")
            .unwrap_or_else(|| panic!("`{anchor}` must clear the stale paint"));
        assert!(
            owner_check < claim_bump && claim_bump < owner_clear && owner_clear < text_clear,
            "`{anchor}` must check ownership, revoke the claim, then clear owner and text"
        );
    }
}
