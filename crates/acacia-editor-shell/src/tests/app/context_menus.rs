/// INVARIANT: inspector component section actions live on a NATIVE right-click
/// context menu on the section header AND a visible icon-button affordance
/// (dogfood finding E14 — a hidden-only right-click gesture gave zero on-screen
/// discoverability). The `ComponentActionMenuButton` component and the
/// hand-rolled `component-menu` PopupWindow from an earlier design stay gone; a
/// `ContextMenuArea` (`comp-ctx`) inside each `SectionHeader` hosts a `Menu`
/// whose Reset Component / Remove Component / Remove Script items are each
/// built conditionally on `root.item.script` (an `if`, not merely `enabled:`),
/// so a section never shows a permanently-greyed, inapplicable action. Both a
/// small `FlatButton` (the visible affordance) and a right-button-down branch
/// on the header show the same `comp-ctx` menu; both are gated on the same
/// condition (node-target, is-removable, not a multi-node selection).
/// `enabled: false` kills the ContextMenuArea's own auto-trigger; `show()` is
/// the last statement of each caller so the synchronously-blocking native
/// NSMenu sees the correct state.
#[test]
fn component_actions_use_native_context_menu() {
    let inspector_src = super::inspector_ui_source();

    // Tombstone: the old ellipsis button component and the component-menu
    // PopupWindow are gone from inspector.slint (the new affordance is an
    // inline FlatButton, not a named component of its own).
    assert!(
        !inspector_src.contains("ComponentActionMenuButton"),
        "the per-section ellipsis ComponentActionMenuButton must be removed from inspector.slint"
    );
    assert!(
        !inspector_src.contains("component-menu"),
        "the hand-rolled component-menu PopupWindow must be removed from inspector.slint"
    );

    // Presence: a comp-ctx ContextMenuArea with auto-trigger disabled. It lives
    // inside SectionHeader so every section row gets its own instance.
    assert!(
        inspector_src.contains("comp-ctx := ContextMenuArea {"),
        "SectionHeader must contain a comp-ctx ContextMenuArea for right-click actions"
    );
    assert!(
            inspector_src.contains("enabled: false;"),
            "the comp-ctx ContextMenuArea auto-trigger must be disabled; the button/TouchArea show it via show()"
        );

    // The Menu carries all three action titles (Reset Component and Remove Component
    // for regular sections, Remove Script for script sections).
    for title in ["Reset Component", "Remove Component", "Remove Script"] {
        assert!(
            inspector_src.contains(&format!("title: \"{title}\";")),
            "comp-ctx must carry the `{title}` action as a MenuItem title"
        );
    }

    // Reset Component and Remove Component are only BUILT for non-script
    // sections (not merely disabled): a script section's menu never contains
    // them at all.
    assert!(
        inspector_src.contains("if !root.item.script: MenuItem {"),
        "Reset Component and Remove Component must be gated with `if !root.item.script`"
    );
    // Remove Script is only built for script sections.
    assert!(
        inspector_src.contains("if root.item.script: MenuItem {"),
        "Remove Script must be gated with `if root.item.script`"
    );

    // Each item fires the same callback the popup row fired.
    for call in [
        "InspectorContract.reset-component(root.item.component);",
        "InspectorContract.remove-component(root.item.component);",
        "InspectorContract.detach-script(root.item.component);",
    ] {
        assert!(
            inspector_src.contains(call),
            "comp-ctx must keep firing `{call}`"
        );
    }

    // A visible affordance button shows the same menu (dogfood finding E14):
    // the ellipsis-vertical glyph, and at least two call sites for
    // `comp-ctx.show(` (the button's click, and the header's right-click).
    assert!(
        inspector_src.contains("icon: Icons.ellipsis-vertical;"),
        "SectionHeader must expose a visible ellipsis-vertical affordance button for comp-ctx"
    );
    assert!(
        inspector_src.matches("comp-ctx.show(").count() >= 2,
        "both the visible button and the right-click branch must show comp-ctx"
    );

    // The section title TouchArea toggles fold on left click for every
    // section. The right-click menu branch is still gated on the same
    // condition the old button used (node-target, is-removable, not
    // multi-node-selection).
    assert!(
        inspector_src.contains("InspectorContract.toggle-section-fold(root.item.field-key);"),
        "the section title TouchArea must toggle inspector section fold state"
    );
    for token in [
        "root.node-target",
        "root.item.is-removable",
        "!root.multi-node-target",
        "event.button == PointerEventButton.right",
    ] {
        assert!(
            inspector_src.contains(token),
            "the right-click branch must keep `{token}`"
        );
    }

    let touch_pos = inspector_src
        .find("TouchArea {\n        x: root.title-x;")
        .expect("SectionHeader title TouchArea must start at title-x");
    let branch_pos = inspector_src[touch_pos..]
        .find("event.button == PointerEventButton.right")
        .expect("SectionHeader title TouchArea must contain the right-click branch");
    let title_left_branch = &inspector_src[touch_pos..touch_pos + branch_pos];
    for token in [
        "event.button == PointerEventButton.left",
        "event.kind == PointerEventKind.up",
        "InspectorContract.toggle-section-fold(root.item.field-key);",
    ] {
        assert!(
            title_left_branch.contains(token),
            "the title TouchArea left-click branch must contain `{token}`"
        );
    }

    // The tooltip is cleared before show() (ordering guard).
    let down_pos = inspector_src
        .find("event.button == PointerEventButton.right")
        .expect("SectionHeader must add a right-button branch on the TouchArea");
    let branch = &inspector_src[down_pos..];
    let show_pos = branch
        .find("comp-ctx.show(")
        .expect("the right-click branch must show comp-ctx");
    assert!(
        branch[..show_pos].contains("Tooltips.tooltip-text = \"\";"),
        "the right-click branch must clear the overlay tooltip before comp-ctx.show()"
    );
}

/// INVARIANT: every popup that hosts a search FlatField must park focus on the
/// host window's root scope (`EditorActions.focus-window-root()`) before
/// `show()`. Slint's PopupWindow has no `closed` callback, so a popup closed by
/// click-outside or Escape cannot run a teardown hook; instead Slint restores
/// focus to whatever the parent window held when the popup opened. Parking the
/// root scope there means EVERY close path restores focus to the root, whose
/// `changed has-focus` clears `text-input-focused` and unwedges the window.
/// Drop the call from a search popup and a row-chosen close would clear focus
/// fine, but Escape / click-outside would latch the gate and wedge focus.
#[test]
fn popup_search_fields_park_root_focus_before_show() {
    let inspector_src = super::inspector_ui_source();

    // Each search popup's `.show()` call: the enclosing handler — from the
    // `=> {` that opens it back to the `.show()` — must park root focus first.
    let show_calls = [
        ("reference picker", "picker.show();"),
        ("component picker", "component-picker.show();"),
    ];
    for (label, show_call) in show_calls {
        let show_pos = inspector_src
            .find(show_call)
            .unwrap_or_else(|| panic!("{label}: `{show_call}` not found"));
        // The handler body is everything between the `=> {` that opens this
        // handler (the last one before the show call) and the show call.
        let handler_start = inspector_src[..show_pos]
            .rfind("=> {")
            .unwrap_or_else(|| panic!("{label}: no enclosing handler before `{show_call}`"));
        let handler = &inspector_src[handler_start..show_pos];
        assert!(
            handler.contains("EditorActions.focus-window-root()"),
            "{label} must call EditorActions.focus-window-root() before {show_call} \
                 so the popup's search field unwedges focus on every close path"
        );
    }
}

/// INVARIANT: every refresh funnel that can swap the inspector to a different
/// target must call `park_text_focus_before_target_change` before its sinks
/// run. Same-length inspector refreshes reuse the row delegates in place (so
/// a focused field survives the swap with its typed text and `user-edited`
/// flag), wedging the shared `text-input-focused` gate and leaving a phantom
/// caret in whatever row lands at that position (live-found on browser-quest:
/// an asset's "axe" kind string offered to a node's Sort Layer). The park
/// blurs the field at the swap and re-arms the shortcut roots. It does NOT by
/// itself decide where the in-flight edit goes — `changed has-focus` runs
/// deferred, after the sinks — which is why the blur commit is additionally
/// identity-stamped (see `equal_value_selection_swap_keeps_edits_on_the_captured_identity`).
#[test]
fn refresh_funnels_park_text_focus_before_target_swaps() {
    let surface_sync_src = include_str!("../../app/surface_sync.rs");
    let fn_body = |name: &str| {
        let start = surface_sync_src
            .find(name)
            .unwrap_or_else(|| panic!("`{name}` not found in app/surface_sync.rs"));
        let len = surface_sync_src[start..]
            .find("\n}\n")
            .unwrap_or_else(|| panic!("`{name}`: no top-level closing brace"));
        &surface_sync_src[start..start + len]
    };
    for (funnel, sink) in [
        (
            "fn sync_all_surfaces(",
            "dock::sinks::sync_all(window, snapshot, thumbnails)",
        ),
        (
            "fn sync_hints_surfaces(",
            "dock::sinks::sync_hints(window, snapshot, hints, thumbnails)",
        ),
    ] {
        let body = fn_body(funnel);
        assert!(
            body.contains("floating_windows: &FloatingWindows")
                && body.contains("thumbnails: &ThumbnailCache"),
            "{funnel} must receive only its narrow UI capabilities"
        );
        assert!(
            body.contains("floating_windows"),
            "{funnel} must pass the explicit floating-window registry to focus parking"
        );
        let park_pos = body.find("park_text_focus_before_target_change(");
        let sink_pos = body.find(sink);
        match (park_pos, sink_pos) {
            (Some(park), Some(sink)) => assert!(
                park < sink,
                "{funnel} must park text focus BEFORE its sinks swap the rows"
            ),
            _ => panic!("{funnel} must park text focus ahead of its explicit thumbnail-cache sink"),
        }
    }
    // The park itself: gate on the shared focus flag, fire only when the
    // target identity (id or type) actually changes, and give every window's
    // root scope its focus so the owning window's field blurs.
    let park = fn_body("fn park_text_focus_before_target_change(");
    for needle in [
        "get_text_input_focused()",
        "get_inspector_target_id()",
        "get_inspector_target_type()",
        "window.invoke_give_root_focus()",
        "floating.invoke_give_root_focus()",
    ] {
        assert!(
            park.contains(needle),
            "park_text_focus_before_target_change must use `{needle}`"
        );
    }
}
