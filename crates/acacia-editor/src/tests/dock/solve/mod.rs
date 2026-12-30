use super::*;
use crate::dock::model::DockNode;

fn area(w: f32, h: f32) -> Size {
    Size { w, h }
}

#[test]
fn single_leaf_fills_the_area() {
    let tree = DockTree::new(DockNode::leaf("viewport"));
    let layout = solve(&tree, area(1000.0, 600.0));
    assert_eq!(layout.leaves.len(), 1);
    assert!(layout.splitters.is_empty());
    assert_eq!(
        layout.leaves[0].rect,
        Rect {
            x: 0.0,
            y: 0.0,
            width: 1000.0,
            height: 600.0
        }
    );
    assert_eq!(layout.leaves[0].path, Vec::<usize>::new());
}

#[test]
fn horizontal_split_divides_width_minus_gutter() {
    let tree = DockTree::new(DockNode::split(
        Orientation::Horizontal,
        vec![DockNode::leaf("a"), DockNode::leaf("b")],
    ));
    let layout = solve(&tree, area(204.0, 100.0));
    // 204 - 4 (one gutter) = 200, split 50/50 -> 100 each.
    assert_eq!(layout.leaves.len(), 2);
    assert_eq!(layout.splitters.len(), 1);
    assert!((layout.leaves[0].rect.width - 100.0).abs() < 1e-4);
    assert!((layout.leaves[1].rect.width - 100.0).abs() < 1e-4);
    // The gutter sits between them and is full height.
    let g = &layout.splitters[0];
    assert!((g.rect.x - 100.0).abs() < 1e-4);
    assert!((g.rect.width - SPLITTER_THICKNESS).abs() < 1e-4);
    assert!((g.rect.height - 100.0).abs() < 1e-4);
    assert!(g.vertical, "a horizontal split has a vertical gutter bar");
    assert_eq!(g.gutter, 0);
    assert_eq!(g.split_path, Vec::<usize>::new());
}

#[test]
fn leaves_do_not_overlap_and_tile_the_axis() {
    // [a | (b / c) | d] horizontal with a nested vertical split.
    let tree = DockTree::new(DockNode::split(
        Orientation::Horizontal,
        vec![
            DockNode::leaf("a"),
            DockNode::split(Orientation::Vertical, vec![DockNode::leaf("b"), DockNode::leaf("c")]),
            DockNode::leaf("d"),
        ],
    ));
    let layout = solve(&tree, area(900.0, 600.0));
    assert_eq!(layout.leaves.len(), 4);
    // Two vertical gutters (top split) + one horizontal gutter (nested) = 3.
    assert_eq!(layout.splitters.len(), 3);

    // b and c share a column and stack vertically without overlap.
    let b = layout.leaves.iter().find(|l| l.tabs == ["b"]).unwrap();
    let c = layout.leaves.iter().find(|l| l.tabs == ["c"]).unwrap();
    assert!((b.rect.x - c.rect.x).abs() < 1e-4, "b and c align in x");
    assert!(b.rect.y + b.rect.height <= c.rect.y + 1e-3, "b sits above c");

    // The nested splitter is addressed by the path to the inner split.
    let inner = layout
        .splitters
        .iter()
        .find(|s| !s.vertical)
        .expect("nested vertical split has a horizontal gutter");
    assert_eq!(inner.split_path, vec![1]);
}

#[test]
fn paths_resolve_back_to_the_right_panels() {
    let tree = DockTree::new(DockNode::split(
        Orientation::Horizontal,
        vec![
            DockNode::leaf("world-hierarchy"),
            DockNode::split(
                Orientation::Vertical,
                vec![
                    DockNode::leaf("viewport"),
                    DockNode::leaf_tabs(vec!["assets".into(), "log".into()]),
                ],
            ),
            DockNode::leaf("inspector"),
        ],
    ));
    let layout = solve(&tree, area(1280.0, 720.0));
    for leaf in &layout.leaves {
        // Every solved leaf path round-trips to a leaf node carrying the same tabs.
        match tree.node_at(&leaf.path) {
            Some(DockNode::Leaf { tabs, .. }) => assert_eq!(tabs, &leaf.tabs),
            other => panic!("path {:?} did not resolve to its leaf: {other:?}", leaf.path),
        }
    }
}

#[test]
fn weights_drive_proportional_sizes() {
    let mut tree = DockTree::new(DockNode::split(
        Orientation::Horizontal,
        vec![DockNode::leaf("a"), DockNode::leaf("b")],
    ));
    tree.set_split_boundary(
        &[],
        0,
        0.75,
        crate::dock::model::SplitBounds {
            min_before: 0.1,
            min_after: 0.1,
            max_before: None,
            max_after: None,
        },
    );
    let layout = solve(&tree, area(404.0, 100.0)); // 400 usable
    let a = layout.leaves.iter().find(|l| l.tabs == ["a"]).unwrap();
    let b = layout.leaves.iter().find(|l| l.tabs == ["b"]).unwrap();
    assert!((a.rect.width - 300.0).abs() < 1e-3);
    assert!((b.rect.width - 100.0).abs() < 1e-3);
}

#[test]
fn solve_with_min_enforces_panel_minimum_and_scales_when_overconstrained() {
    let tree = DockTree::new(DockNode::split(
        Orientation::Horizontal,
        vec![DockNode::leaf("a"), DockNode::leaf("b")],
    ));
    let layout = solve_with_min(&tree, area(604.0, 200.0), |panel| {
        (panel == "b").then_some([420.0, 120.0])
    });
    let a = layout.leaves.iter().find(|l| l.tabs == ["a"]).unwrap();
    let b = layout.leaves.iter().find(|l| l.tabs == ["b"]).unwrap();
    assert!((b.rect.width - 420.0).abs() < 1e-3);
    assert!((a.rect.width - 180.0).abs() < 1e-3);

    let tight = solve_with_min(&tree, area(404.0, 200.0), |panel| match panel {
        "a" => Some([300.0, 100.0]),
        "b" => Some([300.0, 100.0]),
        _ => None,
    });
    assert!((tight.leaves[0].rect.width - 200.0).abs() < 1e-3);
    assert!((tight.leaves[1].rect.width - 200.0).abs() < 1e-3);
}
