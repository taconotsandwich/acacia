use super::assets_and_builds::item_has_presence_condition;

/// Pull the `kebab-case` callback names a Slint MenuBar block fires through one
/// global. Property writes (for example `renaming-node-id = …`) are skipped.
fn global_callbacks(menubar_src: &str, global: &str) -> std::collections::BTreeSet<String> {
    let mut names = std::collections::BTreeSet::new();
    let mut rest = menubar_src;
    let marker = format!("{global}.");
    while let Some(pos) = rest.find(&marker) {
        rest = &rest[pos + marker.len()..];
        let name: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '-')
            .collect();
        let after = &rest[name.len()..];
        // A callback invocation is followed by `(`; a property write by ` =`.
        if after.trim_start().starts_with('(') {
            names.insert(name);
        }
    }
    names
}

/// Slice the verbatim MenuBar block out of `dock/region.slint` (the floating
/// window's copy). The block spans the first `MenuBar {` to the PanelBody
/// comment that follows it; parsing the source rather than the live component
/// keeps the test backend-free.
fn floating_menubar_block(region_src: &str) -> &str {
    let start = region_src
        .find("MenuBar {")
        .expect("FloatingPanelWindow must declare a MenuBar");
    let tail = &region_src[start..];
    let end = tail
        .find("// Absolute geometry, mirroring DockLeaf")
        .expect("MenuBar block must precede the PanelBody geometry comment");
    &tail[..end]
}

/// Slice the `wire_floating_action_forwarders` body out of its owner module.
pub(super) fn forwarder_block(forwarder_src: &str) -> &str {
    let start = forwarder_src
        .find("fn wire_floating_action_forwarders")
        .expect("forwarder fn must exist");
    &forwarder_src[start..]
}

#[test]
fn floating_panel_lifecycle_is_split_from_dock_callbacks() {
    let app_src = include_str!("../../app.rs");
    let dock_actions_src = include_str!("../dock_actions.rs");
    let dock_floating_src = include_str!("../dock_floating.rs");

    assert!(
        app_src.contains("mod dock_floating;"),
        "floating panel lifecycle must have a focused app module"
    );
    for token in [
        "FLOATING_WINDOWS",
        "for_each_floating_window",
        "find_floating_window_map",
        "restore_floating_panels",
        "show_floating_panel_inner",
        "order_window_front",
    ] {
        assert!(
            dock_floating_src.contains(token),
            "dock_floating must own `{token}`"
        );
        assert!(
            !dock_actions_src.contains(token),
            "dock action callbacks must not own floating lifecycle token `{token}`"
        );
    }
}

/// Every callback the floating window's MenuBar fires must have a matching
/// `on_<name>` forwarder in `wire_floating_action_forwarders`, or activating
/// that menu item from a floated window is a silent no-op (the floating
/// bridge's callback is unconnected). This is the exact bug class behind the
/// originally-inert Edit > Project Settings entry; the source-level guard
/// fails the build if a future MenuBar item is added without its forwarder.
#[test]
fn floating_menu_callbacks_are_all_forwarded() {
    let region_src = super::dock_region_ui_source();
    let forwarder_src = include_str!("../floating_forwarders.rs");
    let menubar = floating_menubar_block(region_src);
    let forwarders = forwarder_block(forwarder_src);

    let mut fired = global_callbacks(menubar, "EditorActions");
    fired.extend(global_callbacks(menubar, "EditorBridge"));
    assert!(
        fired.contains("enter-play")
            && fired.contains("select-project-settings")
            && fired.contains("toggle-panel"),
        "sanity: parsed MenuBar should fire the known Edit/Window callbacks: {fired:?}"
    );

    let missing: Vec<&String> = fired
        .iter()
        .filter(|name| {
            let on_ident = format!("on_{}", name.replace('-', "_"));
            !forwarders.contains(&on_ident)
        })
        .collect();
    assert!(
        missing.is_empty(),
        "floating MenuBar fires callbacks with no forwarder in \
             wire_floating_action_forwarders (their menu items are inert on a \
             floated window): {missing:?}"
    );
}

/// The Window menu iterates `EditorBridge.window-menu`; a freshly floated
/// window must receive that model or its Window menu shows only the static
/// "Reset Layout". The dock keeps the menu in one persistent `Rc<VecModel>`
/// that `push_models` mutates in place, and `bind_menu_models` hands the
/// floating bridge that same `ModelRc`, so the menu stays live. Assert the
/// `dock/region.slint` Window menu still drives off `window-menu` (the model
/// `bind_menu_models` shares) so the share target cannot silently drift.
#[test]
fn floating_window_menu_iterates_the_shared_model() {
    let region_src = super::dock_region_ui_source();
    let menubar = floating_menubar_block(region_src);
    assert!(
        menubar.contains("for entry in EditorBridge.window-menu"),
        "floating Window menu must iterate the shared window-menu model that \
             bind_menu_models hands to the floating bridge"
    );
    assert!(
        menubar.contains("for entry in EditorBridge.recent-project-rows"),
        "floating Open Recent menu must iterate the recent-project-rows model \
             that bind_menu_models / refresh_recent_project_rows seed and re-mirror"
    );
}

/// The "New Data Asset" submenu's type list is dynamic: it iterates the
/// `data-asset-types` model the sink populates from the snapshot, and gates an
/// empty list to a disabled Build-Scripts hint. Assert both the main and the
/// floating MenuBars drive off that model so the verbatim-duplicate menus stay
/// in sync (and a freshly built schema reaches the picker without a reload).
/// Also assert the assets panel's browser-ctx ContextMenuArea iterates the same
/// model so the right-click "New <Type>" items stay in sync with the MenuBar.
#[test]
fn new_data_asset_menu_iterates_the_dynamic_type_list() {
    let main_src = super::main_ui_source();
    let region_src = super::dock_region_ui_source();
    let assets_src = super::assets_ui_source();
    for (name, src) in [
        ("main.slint", main_src),
        ("region.slint", region_src),
        ("assets.slint", assets_src),
    ] {
        assert!(
            src.contains("for type-name in EditorBridge.data-asset-types: MenuItem"),
            "{name} New Data Asset menu must iterate the data-asset-types model"
        );
        assert!(
            src.contains("EditorActions.create-data-asset(type-name)"),
            "{name} New Data Asset items must fire create-data-asset with the type"
        );
        assert!(
            src.contains("if EditorBridge.data-asset-types.length == 0"),
            "{name} New Data Asset menu must gate an empty schema to a hint item"
        );
    }
}

/// INVARIANT: assets panel actions live on NATIVE right-click context menus,
/// not the old `AssetBrowserActionsButton` / `AssetActionsButton` ellipsis
/// buttons and the hand-rolled PopupWindow menus. Two panel-level
/// ContextMenuAreas replace them: `browser-ctx` for the panel background
/// (creation / import / view actions) and `item-ctx` for individual asset
/// items (open / reveal / instantiate / reimport / move / delete). Both
/// have `enabled: false` so the auto-trigger is dead; `browser-ctx` is
/// shown from a background TouchArea and `item-ctx` is shown from the
/// tile/row TouchAreas after selecting the asset.
#[test]
fn asset_actions_use_native_context_menus() {
    let assets_src = super::assets_ui_source();
    // Tombstone: the ellipsis button components and the PopupWindow menus
    // (plus their detached anchors) are gone.
    assert!(
        !assets_src.contains("AssetBrowserActionsButton"),
        "the AssetBrowserActionsButton ellipsis component must be removed from assets.slint"
    );
    assert!(
        !assets_src.contains("AssetActionsButton"),
        "the AssetActionsButton ellipsis component must be removed from assets.slint"
    );
    assert!(
        !assets_src.contains("browser-menu := PopupWindow")
            && !assets_src.contains("browser-menu.show("),
        "the hand-rolled browser-menu PopupWindow must be removed from assets.slint"
    );
    assert!(
        !assets_src.contains("asset-item-menu := PopupWindow")
            && !assets_src.contains("asset-item-menu.show("),
        "the hand-rolled asset-item-menu PopupWindow (and its anchor) must be removed"
    );

    // Presence: browser-ctx and item-ctx ContextMenuAreas, both with auto-
    // trigger disabled.
    assert_eq!(
        assets_src
            .matches("browser-ctx := ContextMenuArea {")
            .count(),
        1,
        "assets panel must have one browser-ctx ContextMenuArea for panel-background right-click"
    );
    assert_eq!(
        assets_src.matches("item-ctx := ContextMenuArea {").count(),
        1,
        "assets panel must have one item-ctx ContextMenuArea for per-asset right-click"
    );
    // Both ContextMenuAreas have enabled: false so the auto-trigger is dead.
    assert!(
        assets_src.matches("enabled: false;").count() >= 2,
        "both ContextMenuAreas must have enabled: false so the auto-trigger is dead"
    );

    // browser-ctx carries all creation, import, and view-toggle actions.
    for title in [
        "New Folder",
        "New Material",
        "New Animation Clip",
        "New UI Document",
        "New Script",
        "New Cube",
        "New Sphere",
        "New Plane",
        "New Capsule",
        "Import Asset…",
        "Refresh Database",
        "Reimport Stale Assets",
        "Thumbnail Grid",
        "Dense List",
    ] {
        assert!(
            assets_src.contains(&format!("title: \"{title}\";")),
            "browser-ctx must carry the `{title}` action as a MenuItem title"
        );
    }

    // item-ctx carries all per-asset actions.
    for title in [
        "Open",
        "Reveal in File Manager",
        "Instantiate",
        "Reimport",
        "Move",
        "Delete",
    ] {
        assert!(
            assets_src.contains(&format!("title: \"{title}\";")),
            "item-ctx must carry the `{title}` action as a MenuItem title"
        );
    }

    // View-toggle items keep their enabled gates from the popup (so only the
    // inactive mode is offered as a clickable option).
    assert!(
        assets_src.contains("enabled: EditorBridge.assets-list-view;"),
        "Thumbnail Grid must be enabled only when list view is active (switching away from it)"
    );
    assert!(
        assets_src.contains("enabled: !EditorBridge.assets-list-view;"),
        "Dense List must be enabled only when grid view is active (switching away from it)"
    );

    // The Instantiate item keeps its kind gate, now on the canonical "Node"
    // kind (unified with the registry/importer type name).
    assert!(
        assets_src.contains("enabled: EditorBridge.selected-asset-kind == \"Node\";"),
        "Instantiate must stay gated on selected-asset-kind == Node"
    );

    for (title, condition) in [
        ("New Material", "EditorBridge.can-create-material"),
        (
            "New Animation Clip",
            "EditorBridge.can-create-animation-clip",
        ),
        ("New Timeline", "EditorBridge.can-create-timeline"),
        ("New UI Document", "EditorBridge.can-create-ui-document"),
        ("New Cube", "EditorBridge.can-create-primitive-mesh"),
        ("New Sphere", "EditorBridge.can-create-primitive-mesh"),
        ("New Plane", "EditorBridge.can-create-primitive-mesh"),
        ("New Capsule", "EditorBridge.can-create-primitive-mesh"),
    ] {
        assert!(
                item_has_presence_condition(assets_src, title, condition),
                "assets panel native context menu `{title}` must be absent unless `{condition}` is true"
            );
    }

    // Each split view selects the asset before requesting its parent's native
    // menu. AssetContent then forwards both requests to item-ctx.show().
    for (name, view_src) in [
        (
            "asset_list.slint",
            include_str!("../../../ui/panels/asset_list.slint"),
        ),
        (
            "asset_grid.slint",
            include_str!("../../../ui/panels/asset_grid.slint"),
        ),
    ] {
        let down_pos = view_src
            .find("} else if (event.button == PointerEventButton.right")
            .unwrap_or_else(|| panic!("{name} must add an item right-button branch"));
        let branch = &view_src[down_pos..];
        let select_pos = branch
            .find("EditorActions.select-asset(tile.id);")
            .unwrap_or_else(|| panic!("{name} must select the asset before showing its menu"));
        let show_pos = branch
            .find("root.show-item-menu(")
            .unwrap_or_else(|| panic!("{name} must request the parent item menu"));
        assert!(
            select_pos < show_pos,
            "{name} must select the asset before requesting the native item menu"
        );
        assert!(
            branch[..show_pos].contains("Tooltips.tooltip-text = \"\";"),
            "{name} must clear the overlay tooltip before requesting the native item menu"
        );
    }

    let content_src = include_str!("../../../ui/panels/asset_content.slint");
    assert_eq!(
        content_src
            .matches("show-item-menu(abs-x, abs-y) => {")
            .count(),
        2,
        "AssetContent must handle item-menu requests from both list and grid views"
    );
    assert_eq!(
        content_src.matches("item-ctx.show({").count(),
        2,
        "both AssetContent view handlers must open the native item context menu"
    );
}
