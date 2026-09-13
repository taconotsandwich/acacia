/// The editor has one live-world hierarchy and one asset-local structure
/// surface. Asset Structure owns opened Node assets, UI documents, and CSS
/// stylesheets, so the old split Node/UI hierarchy panel ids must not return.
#[test]
fn authoring_hierarchies_use_world_and_asset_structure_surfaces() {
    let region_src = super::dock_region_ui_source();
    let bridge_src = super::bridge_ui_source();
    let hierarchy_src = super::hierarchy_ui_source();
    let main_ui_src = super::main_ui_source();
    let sinks_src = include_str!("../../dock/sinks.rs");
    let hierarchy_sink_src = include_str!("../../dock/sinks/hierarchy.rs");
    let asset_structure_sink_src = include_str!("../../dock/sinks/asset_structure.rs");
    let node_asset_sink_src = include_str!("../../dock/sinks/asset_structure/node_asset.rs");
    let ui_document_asset_sink_src =
        include_str!("../../dock/sinks/asset_structure/ui_document.rs");
    let css_stylesheet_asset_sink_src =
        include_str!("../../dock/sinks/asset_structure/css_stylesheet.rs");

    for (id, title, component, rows, contract, contract_src) in [
        (
            "world-hierarchy",
            "World Hierarchy",
            "WorldHierarchyPanel",
            "world-hierarchy-rows",
            "WorldHierarchyContract",
            include_str!("../../../ui/panels/world_hierarchy_contract.slint"),
        ),
        (
            "asset-structure",
            "Asset Structure",
            "AssetStructurePanel",
            "asset-structure-rows",
            "AssetStructureContract",
            include_str!("../../../ui/panels/asset_structure_contract.slint"),
        ),
    ] {
        assert_eq!(
            acacia_editor::panels::descriptor(id).map(|descriptor| descriptor.title),
            Some(title),
            "the editor panel registry must title `{id}` `{title}`"
        );
        assert!(
            region_src.contains(&format!("if panel-id == \"{id}\": {component}")),
            "PanelBody must dispatch `{id}` to `{component}`"
        );
        assert!(
            contract_src.contains(&format!("export global {contract}"))
                && contract_src.contains(rows),
            "`{contract}` must keep separate `{rows}` state"
        );
        assert!(
            !bridge_src.contains(rows),
            "`{rows}` belongs to `{contract}`, not to the shared EditorBridge"
        );
    }

    assert!(
        hierarchy_src.contains("export component AssetStructurePanel inherits Rectangle"),
        "Asset Structure must be the single asset-local authoring surface"
    );
    assert!(
        hierarchy_src.contains("title: \"World\";")
            && hierarchy_src.contains("title: \"Asset Structure\";")
            && hierarchy_src.contains("AssetStructureContract.asset-structure-kind + \" | \""),
        "hierarchy scope headers must visibly distinguish live world nodes from opened asset structure"
    );
    assert!(
        hierarchy_src.contains("placeholder: \"Filter Asset Structure\";"),
        "Asset Structure filter must use the exact panel name"
    );
    assert!(
        sinks_src.contains("set_world_hierarchy(&surfaces, snapshot);")
            && sinks_src.contains("set_asset_structure(&surfaces, snapshot);")
            && hierarchy_sink_src.contains("fn set_world_hierarchy")
            && asset_structure_sink_src.contains("fn set_asset_structure")
            && node_asset_sink_src.contains("fn set_node_asset_structure")
            && ui_document_asset_sink_src.contains("fn set_ui_document_structure")
            && css_stylesheet_asset_sink_src.contains("fn set_css_stylesheet_structure"),
        "sink code must keep one world builder and one typed Asset Structure dispatcher"
    );
    assert!(
        acacia_editor::panels::descriptor("node-hierarchy").is_none()
            && acacia_editor::panels::descriptor("ui-hierarchy").is_none()
            && !region_src.contains("NodeHierarchyPanel")
            && !region_src.contains("UiHierarchyPanel")
            && !bridge_src.contains("node-hierarchy-rows")
            && !bridge_src.contains("ui-hierarchy-rows"),
        "old split Node/UI hierarchy panels must not remain as hidden compatibility surfaces"
    );
    assert!(
        acacia_editor::panels::PANELS.iter().all(|descriptor| {
            !descriptor.title.contains("UI Node") && !descriptor.short_title.contains("UI Node")
        }) && !hierarchy_src.contains("UI Node"),
        "UI must remain General-node authoring, not a fourth node dimension"
    );
    for src in [main_ui_src, region_src, hierarchy_src] {
        assert!(
            src.contains("for entry in EditorBridge.node-create-menu-entries: MenuItem")
                && src.contains("EditorActions.create-node-preset(entry.id);"),
            "node creation menus must be driven by managed node declaration entries"
        );
        assert!(
            !src.contains("title: \"UI Node\";"),
            "node creation menus must not expose UI as a node dimension"
        );
    }
}

#[test]
fn viewport_is_world_only_and_asset_preview_owns_asset_scope() {
    let bridge_src = super::bridge_ui_source();
    let region_src = super::dock_region_ui_source();
    let hierarchy_src = super::hierarchy_ui_source();
    let viewport_src = include_str!("../../../ui/panels/viewport.slint");
    let viewport_contract_src = include_str!("../../../ui/panels/viewport_contract.slint");
    let asset_preview_src = include_str!("../../../ui/panels/asset_preview.slint");
    let asset_preview_contract_src =
        include_str!("../../../ui/panels/asset_preview_contract.slint");
    let asset_structure_actions_src = include_str!("../../app/asset_structure_actions.rs");
    let viewport_preview_src = [
        include_str!("../../app/viewport_preview.rs"),
        include_str!("../../../../acacia-editor-host/src/viewport_preview/worlds.rs"),
    ]
    .concat();
    let viewport_input_src = include_str!("../../app/viewport_input.rs");
    let viewport_context_src = include_str!("../../app/viewport_context.rs");
    let world_context_src = include_str!("../../app/world_actions/context.rs");
    let viewport_surfaces_src = include_str!("../../app/viewport_surfaces.rs");
    let sinks_src = include_str!("../../dock/sinks.rs");
    let preview_sink_src = include_str!("../../dock/sinks/preview.rs");

    for token in [
        "viewport-context-kind",
        "viewport-context-label",
        "viewport-context-detail",
        "viewport-context-message",
        "viewport-context-has-preview",
        "callback set-viewport-context(string)",
    ] {
        assert!(
            bridge_src.contains(token),
            "EditorBridge must expose `{token}` for explicit Viewport authoring context"
        );
    }
    assert!(
        region_src.contains("tab.panel-id == \"world-hierarchy\"")
            && region_src.contains("set-viewport-context(\"world\")"),
        "selecting World Hierarchy may keep the world Viewport explicit"
    );
    assert!(
        !region_src.contains("set-viewport-context(\"asset\")")
            && !hierarchy_src.contains("EditorBridge.set-viewport-context(\"asset\")"),
        "Asset Structure must not silently switch the main Viewport into asset mode"
    );
    assert!(
        viewport_src.contains("property <bool> world-context")
            && viewport_src.contains("source: ViewportContract.viewport-frame")
            && viewport_src.contains("if root.world-context: Rectangle")
            && viewport_src.contains("enabled: root.world-context && EditorBridge.has-selection"),
        "ViewportPanel must remain the world authoring surface with world input/actions"
    );
    assert!(
        viewport_contract_src.contains("export global ViewportContract")
            && viewport_contract_src.contains("viewport-view-mode")
            && viewport_contract_src.contains("callback set-viewport-view-mode(int)")
            && viewport_src.contains("ViewportContract.set-viewport-view-mode(0)")
            && viewport_src.contains("ViewportContract.set-viewport-view-mode(1)")
            && viewport_src.contains("active: ViewportContract.viewport-view-mode == 0")
            && viewport_src.contains("active: ViewportContract.viewport-view-mode == 1")
            && viewport_src.contains("icon: Icons.cube")
            && viewport_src.contains("icon: Icons.grid")
            && viewport_input_src.contains("on_set_viewport_view_mode")
            && viewport_input_src.contains("ViewportViewMode::from_index"),
        "Viewport must expose an explicit 3D/2D authoring view switch wired to the renderer"
    );
    assert!(
        asset_preview_src.contains("source: AssetPreviewContract.asset-preview-frame")
            && asset_preview_src.contains("AssetPreviewContract.asset-preview-has-preview")
            && asset_preview_src.contains("AssetPreviewContract.asset-preview-label")
            && asset_preview_src.contains("AssetPreviewContract.asset-preview-detail"),
        "AssetPreviewPanel must own asset-local preview frame and status"
    );
    assert!(
        asset_preview_contract_src.contains("export global AssetPreviewContract"),
        "the Asset Preview panel must declare its own contract global"
    );
    for token in [
        "asset-preview-frame",
        "asset-preview-px-width",
        "asset-preview-px-height",
        "asset-preview-label",
        "asset-preview-detail",
        "asset-preview-message",
        "asset-preview-has-preview",
        "asset-preview-ui-document",
        "asset-preview-ui-mode",
        "set-asset-preview-ui-mode",
    ] {
        assert!(
            asset_preview_contract_src.contains(token),
            "AssetPreviewContract must expose `{token}` for Asset Preview"
        );
        assert!(
            !bridge_src.contains(token),
            "`{token}` belongs to AssetPreviewContract, not to the shared EditorBridge"
        );
    }
    assert!(
        asset_preview_src.contains("AssetPreviewContract.asset-preview-ui-document")
            && asset_preview_src.contains("AssetPreviewContract.set-asset-preview-ui-mode(0)")
            && asset_preview_src.contains("AssetPreviewContract.set-asset-preview-ui-mode(1)")
            && asset_preview_src.contains("AssetPreviewContract.set-asset-preview-ui-mode(2)")
            && asset_preview_src.contains("AssetPreviewContract.set-asset-preview-ui-mode(3)")
            && asset_structure_actions_src.contains("on_set_asset_preview_ui_mode")
            && viewport_preview_src.contains("get_asset_preview_ui_mode"),
        "UIDocument Asset Preview must expose explicit document/overlay/camera/world modes"
    );
    assert!(
        region_src.contains("if panel-id == \"asset-preview\": AssetPreviewPanel"),
        "PanelBody must dispatch the Asset Preview panel"
    );
    assert!(
        !viewport_src.contains("asset-preview-frame"),
        "ViewportPanel must not consume Asset Preview frame state"
    );
    for token in [
        "viewport-target-profiles",
        "viewport-target-profile-index",
        "set-viewport-target-profile",
        "EditorBridge.viewport-target-profiles",
    ] {
        assert!(
            !bridge_src.contains(token) && !viewport_src.contains(token),
            "Viewport must not expose render-target sizing controls; Game View owns preview sizing"
        );
    }
    assert!(
        viewport_surfaces_src.contains("fn is_known_viewport_context_kind")
            && viewport_surfaces_src.contains("kind == \"world\"")
            && viewport_context_src
                .contains("sync_hierarchies_surfaces(window, floating_windows, &snapshot);")
            && world_context_src.contains("bridge.on_set_viewport_context({"),
        "Viewport presentation must validate the world-only context while context orchestration rebuilds hierarchy targets"
    );
    assert!(
        sinks_src.contains("mod preview")
            && preview_sink_src.contains("fn set_viewport_context")
            && preview_sink_src.contains("fn world_viewport_context")
            && preview_sink_src.contains("fn set_asset_preview_context")
            && preview_sink_src.contains("fn asset_preview_context"),
        "sink layer must publish world Viewport labels and separate Asset Preview labels"
    );
}

#[test]
fn game_view_input_is_split_from_world_viewport_input() {
    let app_src = include_str!("../../app.rs");
    let viewport_input_src = include_str!("../../app/viewport_input.rs");
    let game_view_input_src = include_str!("../../app/game_view_input.rs");

    assert!(
        app_src.contains("mod game_view_input;"),
        "Game View input forwarding must have a focused app module"
    );
    assert!(
        viewport_input_src.contains("wire_game_view_input(surface, context, input);"),
        "world viewport input wiring must delegate Game View input forwarding"
    );
    assert!(
        !viewport_input_src.contains("play_backend")
            && !viewport_input_src.contains("playing: &Rc<RefCell<bool>>")
            && !game_view_input_src.contains("playing: &Rc<RefCell<bool>>")
            && !game_view_input_src.contains("Rc<RefCell<PlaySessionState>>")
            && !game_view_input_src.contains("Rc<RefCell<PlayChild>>"),
        "viewport input wiring must use ActionContext instead of raw play authorities"
    );
    for callback in [
        "on_game_view_pointer",
        "on_game_view_moved",
        "on_game_view_key",
    ] {
        assert!(
            game_view_input_src.contains(callback),
            "Game View input module must own `{callback}`"
        );
        assert!(
            !viewport_input_src.contains(callback),
            "world viewport input module must not own `{callback}`"
        );
    }
}

#[test]
fn asset_structure_actions_are_split_from_world_hierarchy_actions() {
    let app_src = include_str!("../../app.rs");
    let world_actions_src = include_str!("../../app/world_actions.rs");
    let asset_structure_actions_src = include_str!("../../app/asset_structure_actions.rs");

    assert!(
        app_src.contains("mod asset_structure_actions;"),
        "Asset Structure callbacks must have a focused app module"
    );
    assert!(
        world_actions_src.contains("wire_asset_structure_actions(surface, actions);"),
        "world action wiring must delegate Asset Structure callbacks"
    );
    for callback in [
        "on_asset_structure_filter_changed",
        "on_toggle_asset_structure_expand",
        "on_select_asset_structure_row",
        "on_set_asset_preview_ui_mode",
    ] {
        assert!(
            asset_structure_actions_src.contains(callback),
            "Asset Structure action module must own `{callback}`"
        );
        assert!(
            !world_actions_src.contains(callback),
            "world hierarchy action module must not own `{callback}`"
        );
    }
}

#[test]
fn world_actions_are_split_by_domain() {
    let coordinator_src = include_str!("../../app/world_actions.rs");
    let context_src = include_str!("../../app/world_actions/context.rs");
    let hierarchy_src = include_str!("../../app/world_actions/hierarchy.rs");
    let nodes_src = include_str!("../../app/world_actions/nodes.rs");

    for delegate in [
        "context::wire_world_context_actions(surface, actions);",
        "nodes::wire_world_node_actions(surface, actions);",
        "hierarchy::wire_world_hierarchy_actions(surface, actions);",
        "wire_asset_structure_actions(surface, actions);",
    ] {
        assert!(
            coordinator_src.contains(delegate),
            "world action coordinator must delegate `{delegate}`"
        );
    }
    assert!(
        !coordinator_src.contains("play_backend")
            && !coordinator_src.contains("playing: &Rc<RefCell<bool>>")
            && !coordinator_src.contains("Rc<RefCell<PlaySessionState>>")
            && !coordinator_src.contains("Rc<RefCell<PlayChild>>"),
        "world authoring wiring must receive the EditorSession, never raw play authorities"
    );

    for callback in ["on_run_managed_command", "on_set_viewport_context"] {
        assert!(
            context_src.contains(callback),
            "world context module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "world action coordinator must not own `{callback}`"
        );
    }

    for callback in [
        "on_select_node",
        "on_select_node_at",
        "on_toggle_expand",
        "on_drop_node",
        "on_world_hierarchy_filter_changed",
    ] {
        assert!(
            hierarchy_src.contains(callback),
            "world hierarchy module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "world action coordinator must not own `{callback}`"
        );
    }

    for callback in [
        "on_create_node_preset",
        "on_duplicate_node",
        "on_save_node_asset",
        "on_apply_node_asset",
        "on_unpack_node_instance",
        "on_delete_node",
        "on_set_node_active",
    ] {
        assert!(
            nodes_src.contains(callback),
            "world node module must own `{callback}`"
        );
        assert!(
            !coordinator_src.contains(callback),
            "world action coordinator must not own `{callback}`"
        );
    }
}

/// INVARIANT: the World Hierarchy and Asset Structure row hover bubbles must
/// anchor to their OWN row (`parent`), not to the panel root. Anchoring `y`
/// against `root` dropped every tooltip below the whole panel instead of under
/// the hovered row -- the same bug fixed for the asset-browser tiles. Each
/// bubble now hangs off `parent.height` and clamps its `x` against the row's own
/// width while keeping the depth-based indent term.
#[test]
fn tree_row_tooltips_anchor_to_their_row_not_the_panel_root() {
    for (name, src) in [
        (
            "world_hierarchy.slint",
            include_str!("../../../ui/panels/world_hierarchy.slint"),
        ),
        (
            "asset_structure.slint",
            include_str!("../../../ui/panels/asset_structure.slint"),
        ),
    ] {
        assert!(
            !src.contains("y: root.height + 3px"),
            "{name}: row tooltips must not anchor y to the panel root (drops below the whole panel)"
        );
        assert_eq!(
            src.matches("y: parent.height + 3px").count(),
            1,
            "{name}: the row tooltip must anchor y to its own row"
        );
        assert!(
            !src.contains("Math.min(root.width - self.width - 6px"),
            "{name}: the row tooltip x clamp must reference the row width, not the panel root"
        );
        assert!(
            src.contains(
                "Math.min(parent.width - self.width - 6px, 10px + row.depth * Theme.indent-step)"
            ),
            "{name}: the row tooltip must clamp x inside its own row using the depth indent"
        );
    }
}
