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
