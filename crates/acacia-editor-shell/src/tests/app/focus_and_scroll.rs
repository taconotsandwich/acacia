/// INVARIANT (dogfood finding X2): a freshly opened/activated text field must
/// not silently drop the first keystroke. `PopupWindow.show()` constructs a
/// brand-new content instance and re-runs its `init` handlers on every open
/// (confirmed in the vendored Slint 1.16 `ShowPopupWindow` codegen: `.show()`
/// calls `PopupId::new(...)` then `PopupId::user_init(...)`), so a search
/// field's `init => { self.focus(); }` reclaims focus from the parked root
/// scope (`EditorActions.focus-window-root()`, run right before `.show()`) the
/// moment the popup opens. The Log command field is freshly instantiated
/// whenever the tab becomes active (region.slint's per-tab
/// `if panel-id == "log"`), so the same idiom applies there without a popup.
#[test]
fn first_focus_keystrokes_are_not_dropped() {
    let inspector_src = super::inspector_ui_source();
    let log_src = include_str!("../../../ui/panels/log.slint");

    let filter_field_positions: Vec<_> = inspector_src
        .match_indices("filter-field := FlatField {")
        .map(|(pos, _)| pos)
        .collect();
    assert_eq!(
        filter_field_positions.len(),
        2,
        "expected exactly 2 named popup search fields (reference picker + \
         component picker)"
    );
    for pos in filter_field_positions {
        // Both fields share a `commit-on-blur: false;` line right after their
        // `init` block; slice up to it and check the field seeds its own
        // focus there.
        let body_end = inspector_src[pos..]
            .find("commit-on-blur")
            .map(|rel| pos + rel)
            .unwrap_or(inspector_src.len());
        let body = &inspector_src[pos..body_end];
        assert!(
            body.contains("init => {") && body.contains("self.focus();"),
            "popup search field at byte {pos} must focus itself in `init`"
        );
    }

    let command_pos = log_src
        .find("placeholder: \"command (e.g. help, spawn-empty)\";")
        .expect("log command field not found");
    let command_end = log_src[command_pos..]
        .find("accepted(text)")
        .map(|rel| command_pos + rel)
        .expect("log command field's accepted handler not found");
    let command_body = &log_src[command_pos..command_end];
    assert!(
        command_body.contains("init => {") && command_body.contains("self.focus();"),
        "log command field must focus itself in `init` on each tab activation"
    );
}

/// INVARIANT (dogfood finding X3, corrected): the originally shipped fix
/// (per-row `scroll-event` handlers plus a `WheelScrollArea` wrapper, added
/// inside every `ListView`'s row template) could never fire. Slint 1.16's
/// `ListView` is built on `Flickable`, and `Flickable::handle_mouse_filter`'s
/// `MouseEvent::Wheel` arm intercepts a `TouchPhase::Started` event
/// unconditionally (confirmed in the vendored `i-slint-core`
/// `items/flickable.rs`) -- Flickable, an ancestor of every row, swallows the
/// event before any row's `TouchArea` ever sees it, discrete notch or not.
/// The real fix (`app::wheel_scroll`) is a window-level winit hook that
/// normalizes a `Started` notch into a synthetic `PointerScrolled` dispatch,
/// which needs none of the per-row plumbing. This asserts none of that inert
/// scaffolding remains anywhere it was added.
#[test]
fn list_views_have_no_inert_per_row_wheel_scaffolding() {
    let widgets_src = include_str!("../../../ui/widgets.slint");
    let log_src = include_str!("../../../ui/panels/log.slint");
    let hierarchy_src = super::hierarchy_ui_source();
    let assets_src = super::assets_ui_source();
    let debugger_src = include_str!("../../../ui/panels/debugger.slint");
    let tasks_src = include_str!("../../../ui/panels/tasks.slint");
    let profiler_src = include_str!("../../../ui/panels/profiler.slint");
    let inspector_src = super::inspector_ui_source();

    for (name, src) in [
        ("widgets.slint", widgets_src),
        ("panels/log.slint", log_src),
        ("panels/hierarchy.slint", hierarchy_src),
        ("panels/assets.slint", assets_src),
        ("panels/debugger.slint", debugger_src),
        ("panels/tasks.slint", tasks_src),
        ("panels/profiler.slint", profiler_src),
        ("panels/inspector.slint", inspector_src),
    ] {
        assert!(
            !src.contains("WheelScrollArea"),
            "{name}: the inert X3 WheelScrollArea workaround must be fully removed"
        );
        assert!(
            !src.contains("list-viewport-y") && !src.contains("target-viewport-y"),
            "{name}: the inert X3 forwarded-viewport plumbing must be fully removed"
        );
        assert!(
            !src.contains("scroll-event(event) => {"),
            "{name}: the inert X3 row scroll-event handler must be fully removed"
        );
    }

    // LayerMaskField's culling-mask popup (a ListView of shared MonoCheck
    // rows) was always a documented gap in the old sweep and needs no
    // wheel-scroll markup of its own now either -- the window-level hook
    // covers it automatically.
    assert_eq!(
        inspector_src
            .matches("component LayerMaskField inherits Rectangle {")
            .count(),
        1,
        "LayerMaskField must still exist unmodified"
    );

    // viewport.slint's own scroll-event (zoom, phase-agnostic by design and
    // unrelated to ListView scrolling) predates the X3 sweep and must stay
    // untouched by its reversal.
    let viewport_src = include_str!("../../../ui/panels/viewport.slint");
    assert_eq!(
        viewport_src.matches("scroll-event(event) => {").count(),
        1,
        "viewport.slint's zoom scroll-event must be untouched"
    );
}

/// INVARIANT (dogfood finding X3, corrected): the window-level winit hook
/// (`app::wheel_scroll::install_wheel_scroll_hook`) must be installed on
/// every window that hosts a `ListView` -- the main editor window and every
/// floating panel window. (The launcher is a separate crate/binary with its
/// own single window and its own copy of the hook; covered by its own test.)
#[test]
fn wheel_scroll_hook_is_installed_on_every_editor_window() {
    let application_src = include_str!("../../app/application.rs");
    assert!(
        application_src.contains("install_wheel_scroll_hook(window.window());"),
        "the main editor window must install the wheel-scroll hook at startup"
    );

    let dock_floating_src = include_str!("../../app/dock_floating.rs");
    assert!(
        dock_floating_src.contains("install_wheel_scroll_hook(floating.window());"),
        "every floating panel window must install the wheel-scroll hook"
    );
}

/// INVARIANT (log auto-scroll yank): the `changed row-count` auto-scroll
/// (finding E24) must only snap the log list to its newest entry while the
/// user is still pinned to the bottom -- otherwise a row streamed in during
/// Play mode yanks the view out from under anyone scrolled up to read a past
/// entry. `pinned-to-bottom` is maintained from `log-list`'s own `changed
/// viewport-y`, and a Slint element may only have a single `changed` block
/// per property, so that block must be the sole one on `viewport-y`.
#[test]
fn log_auto_scroll_only_snaps_while_pinned_to_bottom() {
    let log_src = include_str!("../../../ui/panels/log.slint");

    assert!(
        log_src.contains("property <bool> pinned-to-bottom: true;"),
        "log.slint must track whether the view is pinned to the bottom, defaulting to true"
    );
    assert_eq!(
        log_src.matches("changed viewport-y => {").count(),
        1,
        "log-list may only have a single `changed viewport-y` block"
    );
    assert!(
        log_src.contains(
            "root.pinned-to-bottom = log-list.viewport-y\n                    <= (log-list.visible-height - log-list.viewport-height) + 4px;"
        ),
        "the changed viewport-y block must derive pinned-to-bottom from an at-or-below-the-\
         bottom-bound comparison (viewport-y is 0 at top and most negative at bottom)"
    );
    assert!(
        log_src.contains("if (root.pinned-to-bottom) {\n            log-list.viewport-y = min(0px, log-list.visible-height - log-list.viewport-height);\n        }"),
        "the row-count auto-scroll snap must be gated on pinned-to-bottom"
    );
}
