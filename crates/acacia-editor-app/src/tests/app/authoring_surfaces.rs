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
