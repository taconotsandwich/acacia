use super::*;

fn h(children: Vec<DockNode>) -> DockNode {
    DockNode::split(Orientation::Horizontal, children)
}
fn v(children: Vec<DockNode>) -> DockNode {
    DockNode::split(Orientation::Vertical, children)
}

/// The default-style tree: [World Hierarchy | (Viewport / Assets+Log) | Inspector].
fn sample() -> DockTree {
    DockTree::new(h(vec![
        DockNode::leaf("world-hierarchy"),
        v(vec![
            DockNode::leaf("viewport"),
            DockNode::leaf_tabs(vec!["assets".into(), "log".into()]),
        ]),
        DockNode::leaf("inspector"),
    ]))
}

#[test]
fn mounted_panels_lists_every_tab_in_order() {
    assert_eq!(
        sample().mounted_panels(),
        vec!["world-hierarchy", "viewport", "assets", "log", "inspector"]
    );
}

#[test]
fn find_panel_returns_path_and_tab_index() {
    let tree = sample();
    assert_eq!(tree.find_panel("world-hierarchy"), Some((vec![0], 0)));
    assert_eq!(tree.find_panel("viewport"), Some((vec![1, 0], 0)));
    assert_eq!(tree.find_panel("log"), Some((vec![1, 1], 1)));
    assert_eq!(tree.find_panel("inspector"), Some((vec![2], 0)));
    assert_eq!(tree.find_panel("missing"), None);
}

#[test]
fn is_selected_reflects_leaf_selected_tab() {
    let mut tree = sample();
    assert!(tree.is_selected("assets"));
    assert!(!tree.is_selected("log"));

    let (path, _) = tree.find_panel("log").unwrap();
    tree.select_tab(&path, 1);

    assert!(!tree.is_selected("assets"));
    assert!(tree.is_selected("log"));
    assert!(!tree.is_selected("missing"));
}

#[test]
fn select_panel_selects_the_tab_containing_that_panel() {
    let mut tree = sample();
    assert!(tree.is_selected("assets"));

    assert!(tree.select_panel("log"));
    assert!(!tree.is_selected("assets"));
    assert!(tree.is_selected("log"));
    assert!(!tree.select_panel("missing"));
}

#[test]
fn close_panel_collapses_emptied_leaf_and_its_parent() {
    let mut tree = sample();
    tree.close_panel("viewport");
    // The viewport leaf empties; its parent V-split now has one child
    // (assets/log) and collapses up into the root H-split, flattening to
    // [world hierarchy | assets+log | inspector].
    assert_eq!(
        tree.mounted_panels(),
        vec!["world-hierarchy", "assets", "log", "inspector"]
    );
    assert_eq!(tree.find_panel("assets"), Some((vec![1], 0)));
    match &tree.root {
        DockNode::Split { children, .. } => assert_eq!(children.len(), 3),
        _ => panic!("root should stay a split"),
    }
}

#[test]
fn move_panel_center_appends_a_tab_and_detaches_old_home() {
    let mut tree = sample();
    // Move Inspector into the assets/log leaf as a tab.
    tree.move_panel("inspector", &[1, 1], DropPosition::Center);
    // Inspector's old leaf (root child 2) empties and collapses; root now has
    // two children: hierarchy and the V-split.
    assert_eq!(tree.find_panel("inspector"), Some((vec![1, 1], 2)));
    match &tree.root {
        DockNode::Split { children, .. } => assert_eq!(children.len(), 2),
        _ => panic!("root should stay a split"),
    }
}

#[test]
fn move_panel_to_index_inserts_at_the_requested_slot_not_the_end() {
    let mut tree = sample();
    // The assets/log leaf holds ["assets", "log"]; inserting "scratch" at
    // index 1 must land it BETWEEN them, unlike move_panel's Center branch
    // which always appends (finding E26).
    assert!(tree.move_panel_to_index("scratch", &[1, 1], 1));
    match tree.node_at(&[1, 1]) {
        Some(DockNode::Leaf { tabs, selected }) => {
            assert_eq!(
                tabs,
                &vec!["assets".to_string(), "scratch".to_string(), "log".to_string()]
            );
            assert_eq!(*selected, 1);
        }
        other => panic!("unexpected node: {other:?}"),
    }
}

#[test]
fn move_panel_to_index_clamps_an_out_of_range_index_to_the_end() {
    let mut tree = sample();
    assert!(tree.move_panel_to_index("scratch", &[1, 1], 99));
    match tree.node_at(&[1, 1]) {
        Some(DockNode::Leaf { tabs, selected }) => {
            assert_eq!(tabs.last().map(String::as_str), Some("scratch"));
            assert_eq!(*selected, tabs.len() - 1);
        }
        other => panic!("unexpected node: {other:?}"),
    }
}

#[test]
fn move_panel_to_index_is_a_noop_when_the_target_path_is_not_a_leaf() {
    let mut tree = sample();
    let before = tree.clone();
    // `[1]` is the vertical split node itself, not one of its leaf children.
    assert!(!tree.move_panel_to_index("scratch", &[1], 0));
    assert_eq!(tree, before);
}

#[test]
fn move_panel_edge_splits_the_target_leaf() {
    let mut tree = DockTree::new(DockNode::leaf("viewport"));
    tree.move_panel("world-hierarchy", &[], DropPosition::Edge(Side::Left));
    // Root becomes a horizontal split with World Hierarchy before viewport.
    match &tree.root {
        DockNode::Split { orientation, children } => {
            assert_eq!(*orientation, Orientation::Horizontal);
            assert_eq!(children.len(), 2);
        }
        _ => panic!("root should be a split"),
    }
    assert_eq!(tree.mounted_panels(), vec!["world-hierarchy", "viewport"]);
    assert_eq!(tree.find_panel("world-hierarchy"), Some((vec![0], 0)));
}

#[test]
fn insert_panel_at_root_edge_recreates_side_region() {
    let mut tree = sample();
    tree.close_panel("inspector");

    tree.insert_panel_at_root_edge("inspector", Side::Right, 0.24);

    assert_eq!(tree.find_panel("inspector"), Some((vec![2], 0)));
    match &tree.root {
        DockNode::Split { orientation, children } => {
            assert_eq!(*orientation, Orientation::Horizontal);
            assert_eq!(children.len(), 3);
        }
        _ => panic!("root should be a horizontal split"),
    }
}

#[test]
fn edge_split_into_same_orientation_parent_inserts_sibling() {
    let mut tree = sample();
    // Split the hierarchy leaf on its right with a new panel; parent is the
    // horizontal root, so it inserts a sibling rather than nesting.
    tree.move_panel("scratch", &[0], DropPosition::Edge(Side::Right));
    match &tree.root {
        DockNode::Split { children, .. } => assert_eq!(children.len(), 4),
        _ => panic!("root should stay a split"),
    }
    assert_eq!(tree.find_panel("scratch"), Some((vec![1], 0)));
}

#[test]
fn center_drop_onto_own_solo_leaf_is_noop() {
    let mut tree = sample();
    let before = tree.clone();
    tree.move_panel("world-hierarchy", &[0], DropPosition::Center);
    assert_eq!(tree, before);
}

#[test]
fn normalize_flattens_nested_same_orientation_splits() {
    // A horizontal split whose middle child is another horizontal split.
    let mut tree = DockTree::new(h(vec![
        DockNode::leaf("a"),
        h(vec![DockNode::leaf("b"), DockNode::leaf("c")]),
        DockNode::leaf("d"),
    ]));
    tree.normalize();
    match &tree.root {
        DockNode::Split { orientation, children } => {
            assert_eq!(*orientation, Orientation::Horizontal);
            assert_eq!(children.len(), 4, "nested same-axis split should flatten");
            let sum: f32 = children.iter().map(|c| c.weight).sum();
            assert!((sum - 1.0).abs() < 1e-5, "weights renormalize to 1.0");
        }
        _ => panic!("root should stay a split"),
    }
    assert_eq!(tree.mounted_panels(), vec!["a", "b", "c", "d"]);
}

#[test]
fn normalize_keeps_cross_orientation_nesting() {
    let mut tree = DockTree::new(h(vec![
        DockNode::leaf("a"),
        v(vec![DockNode::leaf("b"), DockNode::leaf("c")]),
    ]));
    let expected = tree.clone();
    tree.normalize();
    // Already-normal: weights equal, no flattening across axes.
    assert_eq!(tree, expected);
}

#[test]
fn empty_tree_normalizes_to_single_empty_leaf() {
    let mut tree = DockTree::new(DockNode::empty());
    tree.normalize();
    assert_eq!(tree.root, DockNode::empty());
    assert!(tree.mounted_panels().is_empty());
}

#[test]
fn set_split_boundary_positions_the_boundary_and_conserves_total() {
    let mut tree = DockTree::new(h(vec![DockNode::leaf("a"), DockNode::leaf("b")]));
    tree.set_split_boundary(
        &[],
        0,
        0.7,
        SplitBounds {
            min_before: 0.1,
            min_after: 0.1,
            max_before: None,
            max_after: None,
        },
    );
    match &tree.root {
        DockNode::Split { children, .. } => {
            assert!((children[0].weight - 0.7).abs() < 1e-5);
            assert!((children[1].weight - 0.3).abs() < 1e-5);
        }
        _ => panic!(),
    }
}

#[test]
fn set_split_boundary_respects_min_fraction() {
    let mut tree = DockTree::new(h(vec![DockNode::leaf("a"), DockNode::leaf("b")]));
    // Try to drive the boundary all the way left, past the left child's min.
    tree.set_split_boundary(
        &[],
        0,
        0.0,
        SplitBounds {
            min_before: 0.15,
            min_after: 0.15,
            max_before: None,
            max_after: None,
        },
    );
    match &tree.root {
        DockNode::Split { children, .. } => {
            assert!(children[0].weight >= 0.15 - 1e-5, "left child clamped to min");
            assert!((children[0].weight + children[1].weight - 1.0).abs() < 1e-5);
        }
        _ => panic!(),
    }
}

#[test]
fn set_split_boundary_works_on_a_middle_gutter() {
    let mut tree = DockTree::new(h(vec![DockNode::leaf("a"), DockNode::leaf("b"), DockNode::leaf("c")]));
    // Equal thirds; move the b|c boundary to 0.8 of the extent.
    tree.set_split_boundary(
        &[],
        1,
        0.8,
        SplitBounds {
            min_before: 0.05,
            min_after: 0.05,
            max_before: None,
            max_after: None,
        },
    );
    match &tree.root {
        DockNode::Split { children, .. } => {
            // a unchanged (~1/3); b grows to fill up to 0.8, c gets the rest.
            assert!((children[0].weight - 1.0 / 3.0).abs() < 1e-5);
            let boundary = children[0].weight + children[1].weight;
            assert!((boundary - 0.8).abs() < 1e-5);
            let sum: f32 = children.iter().map(|c| c.weight).sum();
            assert!((sum - 1.0).abs() < 1e-5);
        }
        _ => panic!(),
    }
}

#[test]
fn set_split_boundary_uses_side_specific_minimums() {
    let mut tree = DockTree::new(h(vec![DockNode::leaf("center"), DockNode::leaf("inspector")]));
    tree.set_split_boundary(
        &[],
        0,
        0.9,
        SplitBounds {
            min_before: 0.4,
            min_after: 0.2,
            max_before: None,
            max_after: None,
        },
    );
    match &tree.root {
        DockNode::Split { children, .. } => {
            assert!(
                (children[0].weight - 0.8).abs() < 1e-5,
                "before side stops where the after side reaches its own min"
            );
            assert!(
                (children[1].weight - 0.2).abs() < 1e-5,
                "after side uses its smaller minimum, not the before side's"
            );
        }
        _ => panic!(),
    }
}

#[test]
fn set_split_boundary_clamps_to_maximum_fractions() {
    let mut tree = DockTree::new(h(vec![DockNode::leaf("left"), DockNode::leaf("right")]));
    tree.set_split_boundary(
        &[],
        0,
        0.9,
        SplitBounds {
            min_before: 0.1,
            min_after: 0.1,
            max_before: Some(0.45),
            max_after: None,
        },
    );
    match &tree.root {
        DockNode::Split { children, .. } => {
            assert!((children[0].weight - 0.45).abs() < 1e-5);
            assert!((children[1].weight - 0.55).abs() < 1e-5);
        }
        _ => panic!(),
    }

    tree.set_split_boundary(
        &[],
        0,
        0.1,
        SplitBounds {
            min_before: 0.1,
            min_after: 0.1,
            max_before: None,
            max_after: Some(0.35),
        },
    );
    match &tree.root {
        DockNode::Split { children, .. } => {
            assert!((children[0].weight - 0.65).abs() < 1e-5);
            assert!((children[1].weight - 0.35).abs() < 1e-5);
        }
        _ => panic!(),
    }
}

#[test]
fn select_tab_updates_selection_within_bounds() {
    let mut tree = sample();
    tree.select_tab(&[1, 1], 1);
    match tree.node_at(&[1, 1]) {
        Some(DockNode::Leaf { selected, .. }) => assert_eq!(*selected, 1),
        _ => panic!(),
    }
    // Out-of-range index is ignored.
    tree.select_tab(&[1, 1], 9);
    match tree.node_at(&[1, 1]) {
        Some(DockNode::Leaf { selected, .. }) => assert_eq!(*selected, 1),
        _ => panic!(),
    }
}

#[test]
fn panel_stays_mounted_in_exactly_one_leaf_after_moves() {
    let mut tree = sample();
    tree.move_panel("world-hierarchy", &[2], DropPosition::Center);
    let mounted = tree.mounted_panels();
    let count = mounted.iter().filter(|p| *p == "world-hierarchy").count();
    assert_eq!(count, 1, "a panel must never be mounted twice");
}

#[test]
fn tree_round_trips_through_toml() {
    let tree = sample();
    let text = toml::to_string(&tree.root).expect("serialize");
    let root: DockNode = toml::from_str(&text).expect("deserialize");
    assert_eq!(DockTree::new(root), tree, "toml round-trip must be lossless");
}

#[test]
fn drop_zone_classifies_center_and_edges() {
    assert_eq!(drop_zone(0.5, 0.5), DropPosition::Center);
    assert_eq!(drop_zone(0.35, 0.4), DropPosition::Center); // inner half
    assert_eq!(drop_zone(0.05, 0.5), DropPosition::Edge(Side::Left));
    assert_eq!(drop_zone(0.95, 0.5), DropPosition::Edge(Side::Right));
    assert_eq!(drop_zone(0.5, 0.05), DropPosition::Edge(Side::Top));
    assert_eq!(drop_zone(0.5, 0.95), DropPosition::Edge(Side::Bottom));
    // A near-corner resolves to the single nearest edge.
    assert_eq!(drop_zone(0.1, 0.2), DropPosition::Edge(Side::Left));
}

#[test]
fn normalize_clamps_out_of_range_selected_tab_to_last_tab() {
    let mut tree = DockTree::new(DockNode::Leaf {
        tabs: vec!["a".into(), "b".into()],
        selected: 5,
    });
    tree.normalize();
    assert_eq!(
        tree.root,
        DockNode::Leaf {
            tabs: vec!["a".into(), "b".into()],
            selected: 1,
        }
    );
    assert!(tree.is_selected("b"));
}
