use super::*;
use crate::dock::model::{DropPosition, Side};

fn assert_roundtrip(project: &TempProject, tree: &DockTree, floating: &[String]) {
    let paths = project.paths();
    save(&paths, project.path(), tree, floating).unwrap();
    let loaded = load(&paths, project.path(), &all_panels(), &[])
        .unwrap()
        .expect("a saved layout loads");
    assert_eq!(&loaded.tree, tree);
    assert_eq!(loaded.floating, floating);
}

#[test]
fn saved_drag_weights_round_trip_unchanged() {
    let project = TempProject::new("rounded-drag");
    let mut tree = registry::default_tree();
    let DockNode::Split { children, .. } = &mut tree.root else {
        panic!("default root is a split");
    };
    let DockNode::Split { children, .. } = &mut children[1].node else {
        panic!("default center is a split");
    };
    children[0].weight = 0.5669741;
    children[1].weight = 0.43302578;
    assert_roundtrip(&project, &tree, &[]);
}

fn split_boundaries(node: &DockNode, path: &[usize], out: &mut Vec<(Vec<usize>, usize)>) {
    if let DockNode::Split { children, .. } = node {
        for gutter in 0..children.len() - 1 {
            out.push((path.to_vec(), gutter));
        }
        for (index, child) in children.iter().enumerate() {
            let mut child_path = path.to_vec();
            child_path.push(index);
            split_boundaries(&child.node, &child_path, out);
        }
    }
}

#[test]
fn split_drag_dock_and_undock_sequences_round_trip_unchanged() {
    let project = TempProject::new("drag-sequences");
    let mut tree = registry::default_tree();
    let fractions = [0.5669741, 0.43302578, 1.0 / 3.0, 2.0 / 3.0];
    for step in 0..128 {
        let (target, _) = tree.find_panel(panels::VIEWPORT).unwrap();
        tree.move_panel(panels::GAME_VIEW, &target, DropPosition::Edge(Side::Bottom));
        assert_roundtrip(&project, &tree, &[]);
        let fraction = if step < fractions.len() {
            fractions[step]
        } else {
            step as f32 / 127.0
        };
        let mut boundaries = Vec::new();
        split_boundaries(&tree.root, &[], &mut boundaries);
        for (path, gutter) in boundaries {
            let Some(DockNode::Split { children, .. }) = tree.node_at(&path) else {
                panic!("boundary belongs to a split");
            };
            let total: f32 = children.iter().map(|child| child.weight).sum();
            let pair = children[gutter].weight + children[gutter + 1].weight;
            let minimum = 0.01 * pair / total;
            tree.set_split_boundary(
                &path,
                gutter,
                fraction,
                crate::dock::model::SplitBounds {
                    min_before: minimum,
                    min_after: minimum,
                    max_before: None,
                    max_after: None,
                },
            );
            assert_roundtrip(&project, &tree, &[]);
        }
        tree.close_panel(panels::GAME_VIEW);
        assert_roundtrip(&project, &tree, &[panels::GAME_VIEW.to_string()]);
        let (target, _) = tree.find_panel(panels::VIEWPORT).unwrap();
        tree.move_panel(panels::GAME_VIEW, &target, DropPosition::Center);
        assert_roundtrip(&project, &tree, &[]);
    }
}

#[test]
fn invalid_split_weights_are_rejected() {
    let project = TempProject::new("invalid-weights");
    let paths = project.paths();
    for weights in [
        [-0.1, 0.7, 0.4],
        [0.0, 0.6, 0.4],
        [f32::NAN, 0.6, 0.4],
        [f32::INFINITY, 0.6, 0.4],
        [0.2, 0.6, 0.4],
        [0.2, 0.3, 0.4],
    ] {
        let mut tree = registry::default_tree();
        let DockNode::Split { children, .. } = &mut tree.root else {
            panic!("default root is a split");
        };
        for (child, weight) in children.iter_mut().zip(weights) {
            child.weight = weight;
        }
        save(&paths, project.path(), &tree, &[]).unwrap();
        assert!(load(&paths, project.path(), &all_panels(), &[]).is_err());
    }
}

#[test]
fn noncanonical_structure_is_rejected() {
    let project = TempProject::new("invalid-structure");
    let paths = project.paths();
    let mut tree = registry::default_tree();
    let DockNode::Split { children, .. } = &mut tree.root else {
        panic!("default root is a split");
    };
    let DockNode::Leaf { tabs, selected } = &mut children[0].node else {
        panic!("default left is a leaf");
    };
    *selected = tabs.len();
    save(&paths, project.path(), &tree, &[]).unwrap();
    assert!(load(&paths, project.path(), &all_panels(), &[]).is_err());

    let mut tree = registry::default_tree();
    let DockNode::Split { children, .. } = &mut tree.root else {
        panic!("default root is a split");
    };
    let DockNode::Split { orientation, .. } = &mut children[1].node else {
        panic!("default center is a split");
    };
    *orientation = Orientation::Horizontal;
    save(&paths, project.path(), &tree, &[]).unwrap();
    assert!(load(&paths, project.path(), &all_panels(), &[]).is_err());
}
