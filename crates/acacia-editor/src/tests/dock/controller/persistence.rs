use super::*;

#[test]
fn registered_managed_panels_round_trip_without_requiring_closed_panels() {
    use crate::dock::controller::ManagedPanelDescriptor;
    let project = tempfile::tempdir().unwrap();
    let user = tempfile::tempdir().unwrap();
    let paths = AcaciaPaths::from_root(user.path());
    let descriptors = || {
        ["managed", "managed:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa", "closed"]
            .into_iter()
            .map(|id| ManagedPanelDescriptor {
                id: id.into(),
                title: id.into(),
                closable: true,
                role: PanelRole::Tool,
                default_region: Region::Right,
                default_floating: false,
                min_size: None,
                max_size: None,
            })
            .collect()
    };
    let mut first = DockState::with_paths(paths.clone());
    first.set_managed_panels(descriptors());
    first.bind_project(project.path().to_path_buf()).unwrap();
    first.open_or_select_panel("managed");
    first.open_or_select_panel("managed:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa");
    assert!(first.float_panel("managed:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"));
    first.save().unwrap();
    let mut second = DockState::with_paths(paths);
    second.set_managed_panels(descriptors());
    second.bind_project(project.path().to_path_buf()).unwrap();
    assert!(second.is_panel_mounted("managed"));
    assert!(second.is_floating("managed:aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa"));
    assert!(!second.is_panel_mounted("closed"));
}

#[test]
fn a_layout_shown_in_a_window_is_restored_as_it_was() {
    let project = TempProject::new("shown");
    let open = || {
        let mut state = DockState::with_paths(project.paths());
        state.bind_project(project.path().to_path_buf()).unwrap();
        state.set_area(1904.0, 932.0);
        state.resolve();
        state
    };
    let first = open();
    assert_eq!(first.layout.leaves[0].rect.width(), registry::DEFAULT_LEFT_WIDTH);
    first.save().unwrap();

    let second = open();
    assert_eq!(second.tree, first.tree);
    let rects = |state: &DockState| state.layout.leaves.iter().map(|leaf| leaf.rect).collect::<Vec<_>>();
    assert_eq!(rects(&second), rects(&first));
}

#[test]
fn bind_project_persists_and_restores_across_sessions() {
    let root = std::env::temp_dir().join(format!("acacia-dock-bind-{}", std::process::id()));
    let project = root.join("project");
    let paths = AcaciaPaths::from_root(root.join("user"));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&project).unwrap();

    // Session 1: close Inspector and persist.
    let mut first = DockState::with_paths(paths.clone());
    first.bind_project(project.clone()).unwrap();
    first.toggle_panel(INSPECTOR);
    first.save().unwrap();
    assert!(!first.tree.is_mounted(INSPECTOR));

    // Session 2: a fresh state binding the same project restores the complete
    // v1 panel set after reporting that the incomplete saved layout was rejected.
    let mut second = DockState::with_paths(paths);
    assert!(second.bind_project(project.clone()).is_err());
    assert!(
        second.tree.is_mounted(INSPECTOR),
        "registered v1 panels are ensured on load"
    );
    assert!(second.is_viewport_mounted(), "views are ensured on load");

    // Reset returns to the factory layout (Inspector back).
    second.reset();
    assert!(second.tree.is_mounted(INSPECTOR));

    assert!(!project.join(".editor").exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn bind_project_restores_a_floating_panel_as_floating_not_docked() {
    let root = std::env::temp_dir().join(format!("acacia-dock-float-restore-{}", std::process::id()));
    let project = root.join("project");
    let paths = AcaciaPaths::from_root(root.join("user"));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&project).unwrap();

    // Session 1: float Inspector out into its own window, then persist.
    let mut first = DockState::with_paths(paths.clone());
    first.bind_project(project.clone()).unwrap();
    assert!(first.float_panel(INSPECTOR));
    assert!(!first.tree.is_mounted(INSPECTOR));
    first.save().unwrap();

    // Session 2: a fresh state binding the same project must restore Inspector
    // as FLOATING (so the caller recreates its window), never re-docked into
    // the tree — re-docking is what produced the windowless ghost.
    let mut second = DockState::with_paths(paths);
    second.bind_project(project.clone()).unwrap();
    assert!(
        second.is_floating(INSPECTOR),
        "a panel saved floating restores as floating"
    );
    assert!(
        !second.tree.is_mounted(INSPECTOR),
        "a restored float must not also be docked"
    );
    assert_eq!(
        second.floating_panels(),
        vec![INSPECTOR.to_string()],
        "floating_panels reports the exact set of windows to recreate"
    );
    // The Window menu shows it open (open == docked || floating), and because
    // it is floating the startup path will recreate its window — no ghost.
    let menu = second.window_menu_entries();
    let inspector = menu.iter().find(|entry| entry.id == INSPECTOR).unwrap();
    assert!(inspector.open, "a restored float shows open in the Window menu");

    assert!(!project.join(".editor").exists());
    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn reopened_panel_lands_near_its_home_region() {
    let mut state = DockState::new();
    // Close then reopen Assets; it should rejoin a Bottom-region leaf (the one
    // still holding Log, also a Bottom panel).
    state.toggle_panel(ASSETS);
    state.toggle_panel(ASSETS);
    let (assets_path, _) = state.tree.find_panel(ASSETS).expect("assets remounted");
    match state.tree.node_at(&assets_path) {
        Some(crate::dock::model::DockNode::Leaf { tabs, .. }) => {
            assert!(tabs.iter().any(|t| t == LOG), "should rejoin the log leaf");
        }
        other => panic!("unexpected node: {other:?}"),
    }
}

#[test]
fn dock_floating_inspector_restores_right_region() {
    let mut state = DockState::new();
    state.float_panel(INSPECTOR);

    assert!(state.dock_floating_panel(INSPECTOR));

    assert!(!state.is_floating(INSPECTOR));
    assert_eq!(state.tree.find_panel(INSPECTOR), Some((vec![2], 0)));
}

#[test]
fn dock_floating_panel_restores_its_original_tab_index_not_the_end() {
    // LOG shares a multi-tab leaf with several siblings (ASSETS, DEBUGGER,
    // PROFILER, ...); floating it out and redocking must land it back at its
    // own original slot, not appended after every other tab (finding E26).
    let mut state = DockState::new();
    let (home_path, home_index) = state.tree.find_panel(LOG).expect("log mounted");
    assert_ne!(home_index, 0, "test needs LOG to start mid-stack, not first");

    assert!(state.float_panel(LOG));
    assert!(state.dock_floating_panel(LOG));

    assert!(!state.is_floating(LOG));
    assert_eq!(
        state.tree.find_panel(LOG),
        Some((home_path, home_index)),
        "redock must restore the exact leaf + tab index, not just the leaf"
    );
}

#[test]
fn dock_floating_panel_falls_back_when_the_original_leaf_is_gone() {
    // INSPECTOR is the sole tab of its leaf, so floating it collapses that
    // leaf entirely (normalize removes the now-empty node) -- the recorded
    // origin path no longer resolves to a leaf, so the redock must fall back
    // to the generic near-home-region heuristic instead of silently failing.
    let mut state = DockState::new();

    assert!(state.float_panel(INSPECTOR));
    assert!(state.dock_floating_panel(INSPECTOR));

    assert!(!state.is_floating(INSPECTOR));
    assert!(state.tree.is_mounted(INSPECTOR));
}

#[test]
fn float_and_redock_a_solo_tab_does_not_splice_into_a_compacted_sibling() {
    // Regression test for a dock float/redock corruption: three single-tab
    // sibling leaves under one Split. Floating world-hierarchy (index 0, the
    // sole tab of its leaf) empties and removes that leaf, and normalize()
    // compacts the surviving siblings -- assets shifts from index 1 down to
    // index 0. A path recorded BEFORE that compaction ([0]) would then
    // resolve to assets' leaf, not world-hierarchy's old one; redocking via
    // that stale path spliced the tab into assets instead of falling back.
    // Because world-hierarchy was its leaf's sole tab, `float_panel` must not
    // record an origin at all, so the redock takes the open_panel fallback.
    use crate::dock::model::{DockChild, DockNode, Orientation};

    let mut state = DockState::new();
    state.tree = DockTree::new(DockNode::Split {
        orientation: Orientation::Horizontal,
        children: vec![
            DockChild {
                weight: 1.0 / 3.0,
                node: DockNode::leaf(WORLD_HIERARCHY),
            },
            DockChild {
                weight: 1.0 / 3.0,
                node: DockNode::leaf(ASSETS),
            },
            DockChild {
                weight: 1.0 / 3.0,
                node: DockNode::leaf(INSPECTOR),
            },
        ],
    });

    assert!(state.float_panel(WORLD_HIERARCHY));
    assert!(state.dock_floating_panel(WORLD_HIERARCHY));

    assert!(!state.is_floating(WORLD_HIERARCHY));
    assert!(state.tree.is_mounted(WORLD_HIERARCHY));

    let (assets_path, _) = state.tree.find_panel(ASSETS).expect("assets still mounted");
    match state.tree.node_at(&assets_path) {
        Some(DockNode::Leaf { tabs, .. }) => assert_eq!(
            tabs,
            &vec![ASSETS.to_string()],
            "world-hierarchy must not be spliced into assets' leaf"
        ),
        other => panic!("unexpected node: {other:?}"),
    }
}

#[test]
fn float_and_redock_a_tab_from_a_multi_tab_leaf_returns_to_the_same_slot() {
    // Companion to the solo-tab regression above: when the floated panel is
    // NOT its leaf's sole tab, the leaf survives normalization untouched (no
    // sibling compaction happens), so the recorded origin path must still
    // resolve correctly and the redock must land back at the exact same
    // leaf and tab index.
    use crate::dock::model::{DockChild, DockNode, Orientation};

    let mut state = DockState::new();
    state.tree = DockTree::new(DockNode::Split {
        orientation: Orientation::Horizontal,
        children: vec![
            DockChild {
                weight: 0.5,
                node: DockNode::leaf_tabs(vec![WORLD_HIERARCHY.to_string(), ASSETS.to_string()]),
            },
            DockChild {
                weight: 0.5,
                node: DockNode::leaf(INSPECTOR),
            },
        ],
    });

    assert!(state.float_panel(ASSETS));
    assert!(state.dock_floating_panel(ASSETS));

    assert!(!state.is_floating(ASSETS));
    assert_eq!(
        state.tree.find_panel(ASSETS),
        Some((vec![0], 1)),
        "redock must restore the exact leaf and tab index"
    );
}
