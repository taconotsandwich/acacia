use super::floating_wiring::surface_installed_callbacks;

#[test]
fn asset_structure_ui_templates_live_on_native_context_menu() {
    let hierarchy_src = super::hierarchy_ui_source();
    let inspector_src = super::inspector_ui_source();
    let panel_start = hierarchy_src
        .find("export component AssetStructurePanel inherits Rectangle")
        .expect("AssetStructurePanel must exist");
    let panel = &hierarchy_src[panel_start..];

    assert!(
        !panel.contains("compact-template-buttons")
            && !panel.contains("tooltip: \"Add Panel\";")
            && !panel.contains("tooltip: \"Add Label\";")
            && !panel.contains("tooltip: \"Add Button\";")
            && !panel.contains("icon: Icons.plus;"),
        "UI template insertion must not live in visible toolbar buttons"
    );
    assert!(
            !inspector_src.contains("UiTemplateRow")
                && !inspector_src.contains("ui-template-row")
                && !inspector_src.contains("AssetStructureContract.insert-ui-template("),
            "Inspector must not expose visible UI template buttons; creation belongs on the Asset Structure context menu"
        );
    assert_eq!(
        panel
            .matches("ui-template-ctx := ContextMenuArea {")
            .count(),
        1,
        "Asset Structure must expose one native UI template context menu"
    );

    let menu_start = panel
        .find("ui-template-ctx := ContextMenuArea {")
        .expect("Asset Structure template context menu must exist");
    let menu_end = panel[menu_start..]
        .find("Rectangle {")
        .expect("context menu declaration should end before wrapped content")
        + menu_start;
    let menu = &panel[menu_start..menu_end];
    assert!(
            menu.contains("enabled: false;"),
            "UI template context menu auto-trigger must stay disabled and be shown by right-click handlers"
        );
    assert_eq!(
        menu.matches("enabled: AssetStructureContract.asset-structure-authorable;")
            .count(),
        8,
        "each UI template item must be gated on an authorable UIDocument asset"
    );
    assert!(
        menu.contains("title: \"Add Element\";"),
        "template inserts must live under the `Add Element` submenu"
    );
    // The full runtime element vocabulary, each inserting under the selected
    // element via `insert-ui-template`.
    for (title, call) in [
        ("Panel", "\"panel\");"),
        ("Label", "\"label\");"),
        ("Button", "\"button\");"),
        ("Image", "\"image\");"),
        ("Input", "\"input\");"),
        ("Toggle", "\"toggle\");"),
        ("Slider", "\"slider\");"),
        ("Video", "\"video\");"),
    ] {
        assert!(
            menu.contains(&format!("title: \"{title}\";")),
            "the context menu must expose `{title}`"
        );
        assert!(menu.contains(call), "{title} must call `{call}`");
    }
    // Element operations act on the right-clicked (now selected) element and
    // dispatch through the session via their own bridge callbacks.
    for (title, call) in [
        ("Rename", "AssetStructureContract.renaming-ui-element-id ="),
        ("Duplicate", "AssetStructureContract.duplicate-ui-element("),
        ("Delete", "AssetStructureContract.delete-ui-element("),
    ] {
        assert!(
            menu.contains(&format!("title: \"{title}\";")),
            "the context menu must expose `{title}`"
        );
        assert!(menu.contains(call), "{title} must dispatch `{call}`");
    }

    let row_right_click_pos = panel
        .find("AssetStructureContract.select-asset-structure-row(row.id);")
        .expect("row right-click must select the target element");
    let row_branch = &panel[row_right_click_pos..];
    let row_show_pos = row_branch
        .find("ui-template-ctx.show(")
        .expect("row right-click must show the UI template menu");
    assert!(
        row_branch[..row_show_pos]
            .contains("AssetStructureContract.select-asset-structure-row(row.id);"),
        "row right-click must select the element before showing template actions"
    );
    assert!(
        row_branch[..row_show_pos].contains("Tooltips.tooltip-text = \"\";"),
        "row right-click must clear the overlay tooltip before showing the menu"
    );
    assert!(
            panel.contains("bg-context-touch := TouchArea {")
                && panel.matches("AssetStructureContract.asset-structure-authorable").count() >= 5
                && panel.contains("ui-template-ctx.show({"),
            "empty-space and row right-clicks must expose the same template menu only for authorable documents"
        );

    let bg_start = panel
        .find("bg-context-touch := TouchArea {")
        .expect("empty-space context target must exist");
    let bg_end = panel[bg_start..]
        .find("VerticalLayout {")
        .expect("empty-space context target should end before panel content")
        + bg_start;
    let bg_context = &panel[bg_start..bg_end];
    let clear_pos = bg_context
        .find("AssetStructureContract.select-asset-structure-row(\"\");")
        .expect("empty-space right-click must clear the selected element target");
    let show_pos = bg_context
        .find("ui-template-ctx.show(")
        .expect("empty-space right-click must show the UI template menu");
    assert!(
        clear_pos < show_pos,
        "empty-space right-click must target <body> before the native menu blocks"
    );
}

/// INVARIANT: hierarchy row actions live on a NATIVE right-click context menu,
/// not the old per-row "..." ellipsis button + hand-rolled PopupWindow. The
/// ellipsis `NodeActionsButton` and the `node-menu` PopupWindow (with its
/// detached anchor rectangle) are gone; a single panel-level `ContextMenuArea`
/// hosts a `Menu` with the same actions, shown programmatically from the row's
/// right-button branch. This guards the tombstone (no button / no popup) and the
/// new shape: the Menu carries every action title, the gated items keep their
/// enabled expressions, and the row right-click selects the node BEFORE `show()`
/// (the items act on the selection, and the native menu blocks synchronously, so
/// the select must run first). The hierarchy header create button is also gone:
/// root creation is owned by the Node menu so it cannot drift from the toolbar.
#[test]
fn hierarchy_row_actions_use_native_context_menu() {
    let hierarchy_src = super::hierarchy_ui_source();

    // Tombstone: the ellipsis button component and the node-menu PopupWindow
    // (plus its anchor) are gone.
    assert!(
        !hierarchy_src.contains("NodeActionsButton"),
        "the per-row ellipsis NodeActionsButton must be removed from hierarchy.slint"
    );
    assert!(
        !hierarchy_src.contains("node-menu"),
        "the hand-rolled node-menu PopupWindow (and its anchor) must be removed"
    );
    assert!(
        !hierarchy_src.contains("HierarchyCreateButton")
            && !hierarchy_src.contains("CreatePresetRow"),
        "the hierarchy header add icon and its create popup must be removed"
    );

    // Presence: exactly one panel-level ContextMenuArea hosting a Menu. Its
    // auto-trigger is dead (the row TouchAreas swallow right-down), so it must be
    // shown programmatically — `enabled: false` makes that explicit.
    assert_eq!(
        hierarchy_src
            .matches("node-ctx := ContextMenuArea {")
            .count(),
        1,
        "the hierarchy panel must wrap its content in one ContextMenuArea (node-ctx)"
    );
    assert!(
        hierarchy_src.contains("enabled: false;"),
        "the ContextMenuArea auto-trigger must be disabled; the row shows it via show()"
    );

    // The Menu carries every action title, in popup order, as plain text items
    // (no `icon:` — native macOS menus are text-only, matching the MenuBar).
    // "Create Child Node" is a managed-declaration-driven submenu; its title
    // is still present as the submenu title.
    for title in [
        "Create Child Node",
        "Rename",
        "Duplicate",
        "Save as Node Asset",
        "Delete",
    ] {
        assert!(
            hierarchy_src.contains(&format!("title: \"{title}\";")),
            "the context menu must keep the `{title}` action as a MenuItem title"
        );
    }

    // "Mark for Reparent" and "Move Marked Here" carry extra explanatory text
    // (findings E30 and N14): the former documents the drag-and-drop gesture as
    // an equivalent one-step alternative; the latter folds the marked node's
    // name (or the lack of one) straight into the title, since native MenuItem
    // has no separate caption/tooltip slot to hang the enable-state
    // explanation off of. Both must still open with the original action name so
    // the item reads as the same action, just clarified.
    assert!(
        hierarchy_src.contains("title: \"Mark for Reparent (or drag a row to move it directly)\";"),
        "the context menu must keep `Mark for Reparent` as a MenuItem title, with a drag hint"
    );
    assert!(
        hierarchy_src
            .contains("\"Move Marked Here (\" + EditorBridge.reparent-mark-status + \")\"")
            && hierarchy_src.contains("\"Move Marked Here (nothing marked)\""),
        "the context menu must keep `Move Marked Here` as a MenuItem title, naming the marked node"
    );

    // The Create Child Node submenu iterates managed declarations and gates
    // them to the dimensions a child may legally hang off the selected parent:
    // general always, dimensional entries only under a same-dimension parent.
    // The right-click resolves the selection for the clicked row first (via
    // `select-node-for-context`, which makes the clicked row the active target),
    // so `create-target-dimension` reflects the clicked parent.
    assert!(
        hierarchy_src.contains("for entry in EditorBridge.node-create-menu-entries: MenuItem"),
        "the Create Child Node submenu must be driven by managed node declarations"
    );
    assert!(
            hierarchy_src.contains(
                "enabled: entry.dimension == \"general\" || EditorBridge.create-target-dimension == entry.dimension;"
            ),
            "managed Create Child entries must be gated by declaration dimension"
        );

    // The gated items keep their enabled expressions. Rename's
    // gate spans two lines; match the load-bearing operands rather than the
    // exact wrap so a reflow does not break the guard.
    assert!(
        hierarchy_src.contains("enabled: EditorBridge.inspector-can-rename")
            && hierarchy_src.contains("&& EditorBridge.inspector-selection-count == 1;"),
        "Rename must stay gated on inspector-can-rename && one-node selection"
    );
    assert!(
        hierarchy_src.contains("enabled: EditorBridge.inspector-selection-count == 1;"),
        "Save as Node Asset must stay gated on a single-node selection"
    );
    assert!(
        hierarchy_src.contains("enabled: EditorBridge.reparent-mark-status != \"\";"),
        "Move Marked Here must stay gated on a pending reparent mark"
    );

    // Each item fires the matching EditorBridge callback. The Create Child Node
    // submenu passes the managed declaration id through the same callback the
    // Node menu uses; from the hierarchy context menu they parent under the
    // selection when legal.
    for call in [
        "EditorActions.create-node-preset(entry.id);",
        "EditorBridge.renaming-node-id = EditorBridge.selected-node-id;",
        "EditorActions.duplicate-node();",
        "WorldHierarchyContract.save-node-asset();",
        "WorldHierarchyContract.mark-reparent-source();",
        "WorldHierarchyContract.move-into-selected();",
        "EditorActions.delete-node();",
    ] {
        assert!(
            hierarchy_src.contains(call),
            "the context menu must keep firing `{call}`"
        );
    }

    // The row's right-button branch resolves the selection BEFORE showing the
    // menu (Unity-parity: preserve the set when the row is already selected, else
    // replace it with this row), and `show()` is the last act.
    let down_pos = hierarchy_src
        .find("event.button == PointerEventButton.right")
        .expect("the row TouchArea must add a right-button branch");
    let branch = &hierarchy_src[down_pos..];
    let select_pos = branch
        .find("WorldHierarchyContract.select-node-for-context(row.id);")
        .expect("the right-click branch must resolve the row's selection for the context menu");
    let show_pos = branch
        .find("node-ctx.show(")
        .expect("the right-click branch must show the context menu");
    assert!(
        select_pos < show_pos,
        "the right-click branch must resolve the selection BEFORE node-ctx.show() so the \
             synchronously-blocking native menu's items act on the settled selection"
    );
    // The overlay tooltip is cleared so it does not linger over the native menu.
    assert!(
        branch[..show_pos].contains("Tooltips.tooltip-text = \"\";"),
        "the right-click branch must clear the overlay tooltip before show()"
    );
}

#[test]
fn hierarchy_blank_space_clears_selection_for_root_creation() {
    use acacia_editor::session::EditorSession;
    use acacia_editor::state::{NewNodeParent, NodeDimension};
    use slint::platform::software_renderer::{MinimalSoftwareWindow, RepaintBufferType};
    use slint::platform::{Platform, PointerEventButton, WindowAdapter, WindowEvent};
    use slint::{ComponentHandle, Model};
    use std::cell::RefCell;
    use std::rc::Rc;

    struct SoftwarePlatform {
        window: Rc<MinimalSoftwareWindow>,
    }

    impl Platform for SoftwarePlatform {
        fn create_window_adapter(&self) -> Result<Rc<dyn WindowAdapter>, slint::PlatformError> {
            Ok(self.window.clone())
        }
    }

    const WIDTH: u32 = 1_100;
    const HEIGHT: u32 = 720;

    let software_window = MinimalSoftwareWindow::new(RepaintBufferType::NewBuffer);
    slint::platform::set_platform(Box::new(SoftwarePlatform {
        window: software_window.clone(),
    }))
    .expect("install the headless Slint software platform");
    let ui = crate::MainWindow::new().expect("construct MainWindow on the headless platform");
    software_window.set_size(slint::PhysicalSize::new(WIDTH, HEIGHT));

    let temp = tempfile::tempdir().expect("create hierarchy blank-click project root");
    let project_dir = temp.path().join("hierarchy-blank-click-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None)
        .expect("create hierarchy blank-click editor project");
    let root_id = session
        .snapshot()
        .nodes
        .iter()
        .find(|node| node.parent_id.is_none())
        .expect("project template must expose a root node")
        .id
        .clone();
    assert!(session.select_node(&root_id).is_success());
    let session = Rc::new(RefCell::new(session));
    let thumbnails = Rc::new(crate::thumbnails::create_thumbnail_cache());

    let weak = ui.as_weak();
    let callback_session = Rc::clone(&session);
    let callback_thumbnails = Rc::clone(&thumbnails);
    ui.global::<crate::EditorActions>()
        .on_clear_selection(move || {
            let Some(window) = weak.upgrade() else {
                return;
            };
            let result = callback_session.borrow_mut().clear_selection();
            assert!(
                result.is_success(),
                "blank click must clear session selection"
            );
            let snapshot = callback_session.borrow().snapshot();
            crate::dock::sinks::sync_all(&window, &snapshot, &callback_thumbnails);
        });
    ui.global::<crate::EditorBridge>().on_set_viewport_context({
        let weak = ui.as_weak();
        move |context| {
            if let Some(window) = weak.upgrade() {
                window
                    .global::<crate::EditorBridge>()
                    .set_viewport_context_kind(context);
            }
        }
    });

    let initial_snapshot = session.borrow().snapshot();
    crate::dock::sinks::sync_all(&ui, &initial_snapshot, &thumbnails);
    let mut dock = acacia_editor::dock::controller::DockState::new();
    dock.set_area(WIDTH as f32, HEIGHT as f32 - 20.0);
    crate::dock::bind::push_models(&mut dock, &ui);
    let bridge = ui.global::<crate::EditorBridge>();
    bridge.set_viewport_context_kind("asset".into());
    assert!(bridge.get_has_selection());
    assert!(
        ui.global::<crate::WorldHierarchyContract>()
            .get_world_hierarchy_rows()
            .iter()
            .any(|row| row.id.as_str() == root_id && row.selected),
        "the rendered hierarchy must begin with the root selected"
    );

    ui.show().expect("show MainWindow on the headless platform");
    software_window.window().request_redraw();
    let mut buffer = slint::SharedPixelBuffer::<slint::Rgb8Pixel>::new(WIDTH, HEIGHT);
    let stride = buffer.width() as usize;
    assert!(software_window.draw_if_needed(|renderer| {
        renderer.render(buffer.make_mut_slice(), stride);
    }));

    let hierarchy_leaf = bridge
        .get_dock_leaves()
        .iter()
        .find(|leaf| leaf.selected_panel.as_str() == acacia_editor::panels::WORLD_HIERARCHY)
        .expect("default dock must mount the World Hierarchy panel");
    let position = slint::LogicalPosition::new(
        hierarchy_leaf.x + hierarchy_leaf.w / 2.0,
        hierarchy_leaf.y + hierarchy_leaf.h - 24.0,
    );
    for event in [
        WindowEvent::PointerMoved { position },
        WindowEvent::PointerPressed {
            position,
            button: PointerEventButton::Left,
        },
        WindowEvent::PointerReleased {
            position,
            button: PointerEventButton::Left,
        },
    ] {
        ui.window().dispatch_event(event);
    }

    let cleared = session.borrow().snapshot();
    assert!(cleared.selected_node_id.is_empty());
    assert!(cleared.selected_node_ids.is_empty());
    assert!(!bridge.get_has_selection());
    assert_eq!(bridge.get_create_target_dimension().as_str(), "");
    assert_eq!(bridge.get_viewport_context_kind().as_str(), "world");
    assert!(
        ui.global::<crate::WorldHierarchyContract>()
            .get_world_hierarchy_rows()
            .iter()
            .all(|row| !row.selected),
        "blank-space click must remove every rendered hierarchy selection"
    );

    let (result, created_id) = session.borrow_mut().create_node_with_options(
        Some("Root After Blank Click"),
        NewNodeParent::SelectionOrTopLevel,
        None,
        NodeDimension::D3,
    );
    assert!(result.is_success());
    let created_id = created_id.expect("ordinary creation must return the created node id");
    let created = session
        .borrow()
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == created_id)
        .expect("created node must appear in the session snapshot");
    assert_eq!(
        created.parent_id, None,
        "after the blank-space click, ordinary selection-aware creation must use the world root"
    );
}

/// `reference-picker-opened` makes the picker-open kind/asset-kind main-owned
/// (so a floating picker is not clobbered by the view-state mirror). Like every
/// panel action it must be installed on every window, or opening a reference
/// picker in a floated Inspector window would leave that window's own contract
/// callback unconnected and never reach the main-owned state the sink reads.
#[test]
fn reference_picker_opened_is_forwarded() {
    assert!(
        surface_installed_callbacks().contains("on_reference_picker_opened"),
        "reference-picker-opened must be installed by an ActionSurface-taking \
             installer so a floating picker reaches main-owned state"
    );
}

/// The floating window must own a root FocusScope with the same recovery as
/// MainWindow: `give-root-focus` (the focus-window-root target) plus a
/// `changed has-focus` that clears `text-input-focused`. Without it a popup
/// search field opened in a floating window could not restore focus to that
/// window's own root on close.
#[test]
fn floating_window_has_root_focus_recovery() {
    let region_src = super::dock_region_ui_source();
    assert!(
        region_src.contains("public function give-root-focus()"),
        "FloatingPanelWindow must expose give-root-focus for focus-window-root"
    );
    assert!(
        region_src.contains("root-scope := FocusScope"),
        "FloatingPanelWindow must wrap its content in a root FocusScope"
    );
    assert!(
        region_src.contains("EditorBridge.set-text-focus(false)"),
        "FloatingPanelWindow's root scope must clear text-input-focused when it \
             regains focus (e.g. after a popup search field closes)"
    );
}

/// INVARIANT: every panel's (and the dock tab strip's) LEADING content inset —
/// the gap from the left border to the first glyph/icon — is the single shared
/// `Theme.content-inset`, so the first column lines up at the same distance
/// across every surface. The user complained that panels sat at inconsistent
/// distances (4 / 6 / 10 px) from their borders; normalizing the leading inset
/// to one constant is the fix. This guards against a new panel (or an edit to
/// an existing one) reintroducing a bespoke leading inset.
///
/// Tree-row leading insets add `depth * indent-step` and the inspector's deeper
/// columns add a fixed delta, both ON TOP of `content-inset`, so those sites are
/// asserted to reference `content-inset` rather than to equal a literal.
/// Deliberately NOT asserted (internal gutters, not border-to-content): the
/// profiler detail-column 4px gutters, the grid-tile 6px card padding, field /
/// reference-control inner padding, and the floating overlay insets.
#[test]
fn all_panel_insets_use_content_inset() {
    // The shared constant exists and is the 8px the tab strip already used.
    assert_eq!(
        acacia_editor::theme::CONTENT_INSET,
        8.0,
        "Theme.content-inset must be defined as the shared 8px leading inset"
    );

    let region_src = super::dock_region_ui_source();
    let hierarchy_src = super::hierarchy_ui_source();
    let assets_src = super::assets_ui_source();
    let log_src = include_str!("../../../ui/panels/log.slint");
    let debugger_src = include_str!("../../../ui/panels/debugger.slint");
    let tasks_src = include_str!("../../../ui/panels/tasks.slint");
    let profiler_src = include_str!("../../../ui/panels/profiler.slint");
    let game_view_src = include_str!("../../../ui/panels/game_view.slint");
    let viewport_src = include_str!("../../../ui/panels/viewport.slint");
    let inspector_src = super::inspector_ui_source();

    // Every normalized leading-inset site references the shared constant. The
    // count is the minimum a faithful normalization keeps; an edit may add more
    // (a new panel reusing the inset) but must never drop below it.
    let sites: &[(&str, &str, usize)] = &[
        // Dock tab strips: docked per-tab leading + floating tab leading.
        ("region.slint", region_src, 2),
        // Hierarchy: reparent-mark strip, filter header, tree rows.
        ("hierarchy.slint", hierarchy_src, 3),
        // Assets: folder-tree rows, search header, dense-list folder rows,
        // dense-list asset rows.
        ("assets.slint", assets_src, 5),
        // Log: action strip, log rows, selected-detail pane.
        ("log.slint", log_src, 3),
        // Debugger: status strip + diagnostic rows.
        ("debugger.slint", debugger_src, 2),
        // Tasks: job rows + footer strip.
        ("tasks.slint", tasks_src, 2),
        // Profiler: controls strip (the detail-column 4px gutters stay).
        ("profiler.slint", profiler_src, 1),
        // Game View: header strip.
        ("game_view.slint", game_view_src, 1),
        // Viewport: empty-state label/detail leading insets.
        ("viewport.slint", viewport_src, 1),
        // Inspector: node footer + asset footer (the absolute-x leading columns
        // are asserted separately below).
        ("inspector.slint", inspector_src, 3),
    ];
    for (name, src, min) in sites {
        let n = src.matches("Theme.content-inset").count();
        assert!(
            n >= *min,
            "{name}: expected at least {min} leading insets to reference \
                 Theme.content-inset, found {n}"
        );
    }

    // The inspector's absolute-x leading columns (header checkbox/chevron,
    // section-header chevron, field-row leading) are anchored to the constant
    // so every indent level shifts together; deeper columns add their delta.
    for needle in [
        "property <length> checkbox-x: Theme.content-inset;",
        "property <length> chevron-x: Theme.content-inset;",
        "property <length> leading-padding: Theme.content-inset;",
    ] {
        assert!(
            inspector_src.contains(needle),
            "inspector.slint must anchor its leading column to the constant: `{needle}`"
        );
    }

    // The inspector's field-row labels hug the row's leading edge at a 6px inset
    // that mirrors the value area's 6px trailing inset, framing the row
    // symmetrically; they are deliberately NOT nested under the section-title
    // text column. Pinning the exact literal guards against a regression back to
    // a nested (text-column + indent-step) label column.
    assert!(
        inspector_src.contains("property <length> label-x: 6px;"),
        "inspector.slint must left-align field labels to a 6px inset symmetric with the value area's 6px trailing inset"
    );

    // No normalized header/row leading inset still uses the legacy per-strip
    // (`panel-pad-h`) or per-row (`row-pad-h`) horizontal pads: those left a
    // 6px gap while the tab strip used 8px, which is exactly the inconsistency
    // being removed. The constants stay defined (other chrome may still use
    // them), but no leading inset references them anymore.
    for (name, src) in [
        ("hierarchy.slint", hierarchy_src),
        ("assets.slint", assets_src),
        ("log.slint", log_src),
        ("debugger.slint", debugger_src),
        ("tasks.slint", tasks_src),
        ("profiler.slint", profiler_src),
        ("game_view.slint", game_view_src),
    ] {
        assert!(
            !src.contains("padding-left: Theme.panel-pad-h")
                && !src.contains("padding-left: Theme.row-pad-h"),
            "{name}: a leading inset still uses panel-pad-h / row-pad-h; \
                 normalize it to Theme.content-inset"
        );
    }
}
