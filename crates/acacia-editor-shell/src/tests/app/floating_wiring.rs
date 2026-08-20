use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use super::architecture_contracts::app_rust_sources;
use super::assets_and_builds::item_has_presence_condition;
use super::source_contract::{count_sequence, production_tokens};

fn crate_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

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

/// Slice the verbatim MenuBar block out of the floating window's own UI source.
/// The block spans the first `MenuBar {` to the PanelBody comment that follows
/// it; parsing the source rather than the live component keeps the test
/// backend-free.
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

/// Every global a panel's UI fires callbacks through. `EditorActions` and
/// `EditorBridge` are the shell-wide surfaces; the rest are per-panel contract
/// globals owning the callbacks of exactly one panel. A panel that moves its
/// callbacks onto a contract global of its own adds that global to this list,
/// and the discovery below keeps covering them -- omitting it would let the
/// moved callbacks vanish from this test instead of being checked.
const PANEL_CALLBACK_GLOBALS: [&str; 17] = [
    "EditorActions",
    "EditorBridge",
    "WorldHierarchyContract",
    "AssetStructureContract",
    "InspectorContract",
    "AssetsContract",
    "AssetPreviewContract",
    "LogContract",
    "DebuggerContract",
    "ProfilerContract",
    "TasksContract",
    "ViewportContract",
    "GameViewContract",
    "TimelineContract",
    "AnimationContract",
    "GraphContract",
    "BuildContract",
];

fn slint_sources(root: &std::path::Path, sources: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(root).expect("read UI source directory") {
        let path = entry.expect("read UI source entry").path();
        if path.is_dir() {
            slint_sources(&path, sources);
        } else if path.extension().and_then(|extension| extension.to_str()) == Some("slint") {
            sources.push(path);
        }
    }
}

/// Every `on_<name>` an `ActionSurface`-taking installer wires up. Such an
/// installer writes the callback onto whichever window its surface names, so a
/// name that appears here is live on MAIN *and* on every floating panel window;
/// a callback installed against a bare `&MainWindow` instead would be inert the
/// moment its panel is floated, because a floating window owns its own instance
/// of each Slint global.
///
/// The app module tree is walked on disk rather than through `include_str!`, so
/// a newly added installer module is scanned the day it compiles.
pub(super) fn surface_installed_callbacks() -> BTreeSet<String> {
    let mut sources = vec![crate_root().join("src/app.rs")];
    app_rust_sources(&crate_root().join("src/app"), &mut sources);

    let mut installed = BTreeSet::new();
    for path in sources {
        let source = std::fs::read_to_string(&path).expect("read app Rust source");
        if !source.contains("surface: ActionSurface<'_>") {
            continue;
        }
        let mut rest = source.as_str();
        while let Some(pos) = rest.find(".on_") {
            rest = &rest[pos + 1..];
            let name: String = rest
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if rest[name.len()..].starts_with('(') {
                installed.insert(name);
            }
        }
    }
    installed
}

#[test]
fn floating_panel_lifecycle_is_split_from_dock_callbacks() {
    let app_src = include_str!("../../app.rs");
    let dock_actions_src = include_str!("../../app/dock_actions.rs");
    let dock_floating_src = include_str!("../../app/dock_floating.rs");
    let floating_windows_src = include_str!("../../app/floating_windows.rs");
    let toast_src = include_str!("../../app/toast.rs");
    let ui_resources_src = include_str!("../../app/ui_resources.rs");
    let action_context_src = include_str!("../../app/action_context.rs");

    assert!(
        app_src.contains("mod dock_floating;")
            && app_src.contains("mod floating_windows;")
            && app_src.contains("mod ui_resources;"),
        "floating registry, construction, and cohesive UI ownership must be split"
    );
    for token in [
        "pub(super) struct FloatingWindows {",
        "pub(super) fn for_each(",
        "pub(super) fn find_map",
        "fn weak_snapshot(&self) -> Vec<slint::Weak<FloatingPanelWindow>>",
        "pending_drop: Rc<RefCell<Vec<PendingFloatingDrop>>>",
        "Rc::downgrade(&self.pending_drop)",
        ".position(|pending| pending.id == id)",
        ".map(|index| pending_drop.swap_remove(index))",
        "drop(removed)",
        "std::mem::take(&mut *self.pending_drop.borrow_mut())",
    ] {
        assert!(
            floating_windows_src.contains(token),
            "floating_windows must own registry lifetime token `{token}`"
        );
        assert!(
            !dock_actions_src.contains(token) && !dock_floating_src.contains(token),
            "floating registry token `{token}` must not leak into callers"
        );
    }
    let floating_tokens = production_tokens(floating_windows_src);
    assert_eq!(
        count_sequence(&floating_tokens, &["self", ".", "weak_snapshot", "(", ")"]),
        2,
        "for_each and find_map must both traverse a completed weak snapshot"
    );
    assert_eq!(
        count_sequence(
            &floating_tokens,
            &["self", ".", "windows", ".", "borrow", "(", ")"]
        ),
        1,
        "only weak_snapshot may immutably borrow the live registry"
    );
    assert_eq!(
        count_sequence(&floating_tokens, &["as_weak", "(", ")"]),
        1,
        "weak_snapshot must release the registry borrow before caller callbacks"
    );
    for token in [
        "pub(super) fn restore_panels(",
        "fn show_panel_inner(",
        "fn order_window_front(",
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
    assert!(
        !floating_windows_src.contains("console::")
            && !floating_windows_src.contains("surface_sync::")
            && !dock_floating_src.contains("console::")
            && !dock_floating_src.contains("surface_sync::")
            && !dock_floating_src.contains("dock_actions::"),
        "the floating registry and constructor must not depend back on consumers"
    );
    for field in ["floating_windows: FloatingWindows,", "toasts: ToastQueue,"] {
        assert!(
            ui_resources_src.contains(field),
            "UiResources must exclusively retain `{field}`"
        );
    }
    assert!(
        ui_resources_src.contains("floating_windows: FloatingWindows::new(),")
            && ui_resources_src.contains("toasts: ToastQueue::new(),")
            && action_context_src.contains("ui: UiResources,")
            && action_context_src.contains("fn ui(&self) -> &UiResources"),
        "ActionContext must expose one preconstructed UiResources owner"
    );
    for (name, source) in [
        ("dock_floating.rs", dock_floating_src),
        ("floating_windows.rs", floating_windows_src),
        ("toast.rs", toast_src),
        ("ui_resources.rs", ui_resources_src),
    ] {
        assert!(
            !source.contains("thread_local!"),
            "{name} must not retain an ambient thread-local UI registry"
        );
    }
    assert!(
        !dock_floating_src.contains("FLOATING_WINDOWS")
            && !toast_src.contains("TOASTS")
            && !toast_src.contains("NEXT_TOAST_ID"),
        "the UiResources cutover must not retain legacy floating/toast registries"
    );
}

#[test]
fn failed_floating_construction_rolls_back_at_each_caller() {
    let dock_actions = include_str!("../../app/dock_actions.rs");
    let dock_floating = include_str!("../../app/dock_floating.rs");
    let helper = &dock_actions[dock_actions
        .find("pub(super) fn rollback_failed_float(")
        .expect("failed-float rollback owner")..];
    let redock = helper
        .find("state.dock_floating_panel(panel)")
        .expect("failed-float rollback must redock");
    let report = helper
        .find("push_console_error(")
        .expect("failed-float rollback must report");
    assert!(
        redock < report,
        "rollback must restore DockState before reporting"
    );

    let callers = [
        (
            "application startup restore",
            include_str!("../../app/application.rs"),
            "for (panel, error) in floating_restore_errors {",
        ),
        (
            "panel toggle",
            include_str!("../../app/dock_actions/panels.rs"),
            ".show_panel(&window, &context, panel.as_str())",
        ),
        (
            "panel drag",
            include_str!("../../app/dock_actions/drag.rs"),
            "if let Err(error) = context.ui().floating_windows().show_panel(",
        ),
    ];
    for (caller, source, error_branch) in callers {
        let branch = source
            .find(error_branch)
            .unwrap_or_else(|| panic!("missing {caller} error branch"));
        let rollback = source
            .find("rollback_failed_float(")
            .unwrap_or_else(|| panic!("missing {caller} rollback"));
        assert!(branch < rollback, "{caller} must rollback its failed float");
        assert_eq!(
            source.matches("rollback_failed_float(").count(),
            1,
            "{caller} must have one failed-float rollback"
        );
    }
    assert!(
        !dock_floating.contains("rollback_failed_float")
            && !dock_floating.contains("push_console_error"),
        "the floating constructor must return errors without depending on callers"
    );
}

/// INVARIANT: no panel's actions can be silently unwired for a window class.
/// Slint globals are per-component-instance, so a callback installed against a
/// bare `&MainWindow` is live while its panel is docked and inert the moment the
/// panel is floated -- the exact bug class behind the originally-inert
/// Edit > Project Settings entry. Every callback a registered panel's own UI
/// fires (and every callback the floating window's duplicated MenuBar fires)
/// must therefore be installed by an `ActionSurface`-taking installer, and both
/// window constructors must run the one registry through such a surface.
///
/// The panel list is `acacia_editor::panels::PANELS` and the installer list is
/// the app module tree on disk, so a panel or installer added tomorrow is
/// covered without editing this test.
#[test]
fn every_panel_action_is_installed_through_the_shared_action_surface() {
    let application = std::fs::read_to_string(crate_root().join("src/app/application.rs"))
        .expect("read application.rs");
    let dock_floating = std::fs::read_to_string(crate_root().join("src/app/dock_floating.rs"))
        .expect("read dock_floating.rs");
    assert!(
        application.contains("wire_actions(ActionSurface::main(&window), &actions);"),
        "the composition root must install the registry against the main window's surface"
    );
    assert!(
        dock_floating
            .contains("wire_actions(ActionSurface::floating(&floating, window), actions);"),
        "the floating-panel constructor must install the same registry against each \
         float's own surface, not mirror MAIN's globals"
    );

    let ui_root = crate_root().join("ui");
    let mut fired: BTreeMap<String, BTreeSet<&'static str>> = BTreeMap::new();
    for panel in acacia_editor::panels::PANELS {
        let file = ui_root
            .join("panels")
            .join(format!("{}.slint", panel.id.replace('-', "_")));
        let source = std::fs::read_to_string(&file).unwrap_or_else(|err| {
            panic!(
                "registered panel `{}` must have a UI source at {}: {err}",
                panel.id,
                file.display()
            )
        });
        for global in PANEL_CALLBACK_GLOBALS {
            for name in global_callbacks(&source, global) {
                fired.entry(name).or_default().insert(panel.id);
            }
        }
    }
    // The panel roots delegate most of their chrome to sibling components in the
    // same subtree (hierarchy rows, asset grids, the Inspector's editors), and a
    // callback fired from one of those is just as inert on a float, so the whole
    // subtree counts as panel surface.
    let mut panel_sources = Vec::new();
    slint_sources(&ui_root.join("panels"), &mut panel_sources);
    for file in panel_sources {
        let source = std::fs::read_to_string(&file).expect("read panel UI source");
        for global in PANEL_CALLBACK_GLOBALS {
            for name in global_callbacks(&source, global) {
                fired.entry(name).or_default().insert("panel ui subtree");
            }
        }
    }

    let floating_window = std::fs::read_to_string(ui_root.join("dock/floating_window.slint"))
        .expect("read floating_window.slint");
    let menubar = floating_menubar_block(&floating_window);
    for global in PANEL_CALLBACK_GLOBALS {
        for name in global_callbacks(menubar, global) {
            fired.entry(name).or_default().insert("floating menu bar");
        }
    }
    assert!(
        fired.contains_key("enter-play")
            && fired.contains_key("select-project-settings")
            && fired.contains_key("toggle-panel")
            && fired.contains_key("select-node-at"),
        "sanity: the parsed panels and MenuBar should fire the known callbacks: {:?}",
        fired.keys().collect::<Vec<_>>()
    );

    let installed = surface_installed_callbacks();
    let missing: Vec<String> = fired
        .iter()
        .filter(|(name, _)| !installed.contains(&format!("on_{}", name.replace('-', "_"))))
        .map(|(name, sources)| format!("{name} (fired by {sources:?})"))
        .collect();
    assert!(
        missing.is_empty(),
        "these callbacks have no installer taking an ActionSurface, so they are inert \
         on a floated window: {missing:?}"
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
        assets_src.contains("enabled: AssetsContract.assets-list-view;"),
        "Thumbnail Grid must be enabled only when list view is active (switching away from it)"
    );
    assert!(
        assets_src.contains("enabled: !AssetsContract.assets-list-view;"),
        "Dense List must be enabled only when grid view is active (switching away from it)"
    );

    // The Instantiate item keeps its kind gate, now on the canonical "acacia.node.nodeasset"
    // kind (unified with the registry/importer type name).
    assert!(
        assets_src
            .contains("enabled: EditorBridge.selected-asset-kind == \"acacia.node.nodeasset\";"),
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
            .find("AssetsContract.select-asset(tile.id);")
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
