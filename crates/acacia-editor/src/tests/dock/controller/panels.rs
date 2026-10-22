use super::*;

#[test]
fn viewport_mounted_reflects_the_tree() {
    let mut state = DockState::new();
    assert!(state.is_viewport_mounted());
    assert!(
        state.is_viewport_visible()
            || state.is_asset_preview_visible()
            || state.is_game_view_visible()
    );
    state.tree.close_panel(VIEWPORT);
    state.tree.close_panel(ASSET_PREVIEW);
    state.tree.close_panel(GAME_VIEW);
    assert!(!state.is_viewport_mounted());
    assert!(!state.is_viewport_visible());
    assert!(!state.is_asset_preview_visible());
    assert!(!state.is_game_view_visible());
    // Inspector is unaffected.
    assert!(state.tree.is_mounted(INSPECTOR));
}

#[test]
fn profiler_visible_requires_selected_tab_or_floating_window() {
    let mut state = DockState::new();
    assert!(state.is_profiler_mounted());
    assert!(!state.is_profiler_visible());

    let (path, tab) = state.tree.find_panel(PROFILER).unwrap();
    state.tree.select_tab(&path, tab);

    assert!(state.is_profiler_visible());

    state.tree.close_panel(PROFILER);
    state.floating.push(PROFILER.into());

    assert!(state.is_profiler_mounted());
    assert!(state.is_profiler_visible());
}

#[test]
fn toggle_panel_closes_then_reopens_a_closable_panel() {
    let mut state = DockState::new();
    assert!(state.tree.is_mounted(INSPECTOR));
    state.toggle_panel(INSPECTOR);
    assert!(!state.tree.is_mounted(INSPECTOR), "toggle should close it");
    state.toggle_panel(INSPECTOR);
    assert!(state.tree.is_mounted(INSPECTOR), "toggle should reopen it");
    // Reopened exactly once.
    let count = state
        .tree
        .mounted_panels()
        .iter()
        .filter(|p| *p == INSPECTOR)
        .count();
    assert_eq!(count, 1);
}

#[test]
fn toggle_panel_refuses_to_close_the_non_closable_viewport() {
    let mut state = DockState::new();
    state.toggle_panel(VIEWPORT);
    assert!(state.is_viewport_mounted(), "viewport must stay mounted");
}

#[test]
fn window_menu_entries_expose_open_state_and_closability() {
    let mut state = DockState::new();
    state.toggle_panel(INSPECTOR);

    let menu = state.window_menu_entries();
    let viewport = menu.iter().find(|entry| entry.id == VIEWPORT).unwrap();
    assert!(viewport.open);
    assert!(!viewport.closable);

    let inspector = menu.iter().find(|entry| entry.id == INSPECTOR).unwrap();
    assert!(!inspector.open);
    assert!(inspector.closable);
}

#[test]
fn float_panel_detaches_from_tree_and_keeps_menu_open() {
    let mut state = DockState::new();
    assert!(state.tree.is_mounted(INSPECTOR));

    assert!(state.float_panel(INSPECTOR));

    assert!(!state.tree.is_mounted(INSPECTOR));
    assert!(state.is_floating(INSPECTOR));
    let menu = state.window_menu_entries();
    let inspector = menu.iter().find(|entry| entry.id == INSPECTOR).unwrap();
    assert!(inspector.open);
}

/// `PanelBody` renders a real panel or the id-only placeholder purely on the
/// `selected-panel-known` flag this model publishes, so the flag -- not the Slint
/// source -- is where registry membership is decided. Every registered panel must
/// come through known; a project-declared panel, which has no Slint component of
/// its own, must not.
#[test]
fn leaf_slots_mark_registered_panels_known_and_managed_panels_unknown() {
    let mut state = solved(Size {
        w: 1280.0,
        h: 720.0,
    });

    for descriptor in crate::panels::PANELS {
        assert!(
            state.select_panel(descriptor.id),
            "the factory layout must mount the registered `{}` panel",
            descriptor.id
        );
        state.resolve();
        assert!(
            selected_leaf_slot(&state, descriptor.id).selected_panel_known,
            "`{}` is a registered panel and must reach its own component",
            descriptor.id
        );
    }

    state.set_managed_panels(vec![ManagedPanelDescriptor {
        id: "acacia.tests.plugin.window".to_string(),
        title: "Plugin Window".to_string(),
        closable: true,
        role: PanelRole::Inspector,
        default_region: Region::Right,
        default_floating: false,
    }]);
    assert!(state.open_or_select_panel("acacia.tests.plugin.window"));
    state.resolve();
    assert!(
        !selected_leaf_slot(&state, "acacia.tests.plugin.window").selected_panel_known,
        "a project-declared panel has no dispatch arm and must fall back to the placeholder body"
    );
}

/// The pushed slot for the leaf currently showing `panel`.
fn selected_leaf_slot(state: &DockState, panel: &str) -> DockLeaf {
    let leaf = state
        .layout
        .leaves
        .iter()
        .find(|leaf| leaf.tabs.get(leaf.selected).is_some_and(|tab| tab == panel))
        .unwrap_or_else(|| panic!("`{panel}` must be the selected tab of a solved leaf"));
    state.leaf(leaf)
}

#[test]
fn dock_floating_panel_returns_panel_to_home_region() {
    let mut state = DockState::new();
    state.float_panel(ASSETS);

    assert!(state.dock_floating_panel(ASSETS));

    assert!(!state.is_floating(ASSETS));
    assert!(state.tree.is_mounted(ASSETS));
    let (assets_path, _) = state.tree.find_panel(ASSETS).expect("assets remounted");
    match state.tree.node_at(&assets_path) {
        Some(crate::dock::model::DockNode::Leaf { tabs, .. }) => {
            assert!(
                tabs.iter().any(|tab| tab == LOG),
                "assets should return to the bottom-region tab stack"
            );
        }
        other => panic!("unexpected node: {other:?}"),
    }
}

#[test]
fn a_panel_takes_the_place_only_of_the_selected_tab_beside_it() {
    let mut state = DockState::new();
    assert!(state.select_panel(VIEWPORT));
    assert_eq!(state.selected_beside(GAME_VIEW).as_deref(), Some(VIEWPORT));
    assert!(state.select_panel(GAME_VIEW));
    assert_eq!(state.selected_beside(GAME_VIEW), None);

    // A panel in another leaf takes nobody's place.
    assert!(!state.select_panel_in_place_of(WORLD_HIERARCHY, GAME_VIEW));
    assert!(state.is_game_view_visible());

    assert!(state.select_panel_in_place_of(VIEWPORT, GAME_VIEW));
    assert!(state.is_viewport_visible());
    // The Game View is no longer shown, so there is no place to take.
    assert!(!state.select_panel_in_place_of(ASSET_PREVIEW, GAME_VIEW));
    assert!(state.is_viewport_visible());
}
