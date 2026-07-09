//! The dock layout solver: tree -> pixel rectangles.
//!
//! [`solve`] walks the [`DockTree`] over a given area and emits a flat list of
//! positioned leaf rectangles and splitter (gutter) rectangles. Slint renders
//! these as absolutely-positioned `for` lists; the `path` on each entry lets
//! [`super::bind`] resolve a clicked tab / dragged gutter / drop target back to a
//! tree location. Pure and unit-testable — no Slint, no GPU.

use super::model::{DockNode, DockTree, Orientation};

/// Gutter thickness in logical pixels between split children.
pub const SPLITTER_THICKNESS: f32 = 4.0;

/// A logical-pixel rectangle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Size {
    pub w: f32,
    pub h: f32,
}

/// A solved leaf: where it sits and what it holds.
#[derive(Clone, Debug, PartialEq)]
pub struct LeafLayout {
    pub path: Vec<usize>,
    pub rect: Rect,
    pub tabs: Vec<String>,
    pub selected: usize,
}

/// A solved splitter gutter: the draggable strip between two split children.
#[derive(Clone, Debug, PartialEq)]
pub struct SplitterLayout {
    /// Path to the `Split` node this gutter belongs to.
    pub split_path: Vec<usize>,
    /// Gutter between `children[gutter]` and `children[gutter + 1]`.
    pub gutter: usize,
    pub rect: Rect,
    /// True when the handle is a vertical bar that resizes left/right (the split
    /// is `Horizontal`); false when it is a horizontal bar resizing up/down.
    pub vertical: bool,
    /// The split's left/top edge (px) along its own axis, in dock-area
    /// coordinates. With `axis_available`, lets a cursor position become a
    /// boundary fraction: `(cursor - axis_origin) / axis_available`.
    pub axis_origin: f32,
    /// The px available to children along the split's axis (extent minus the
    /// total gutter thickness).
    pub axis_available: f32,
}

/// The full solved layout for one frame.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Layout {
    pub leaves: Vec<LeafLayout>,
    pub splitters: Vec<SplitterLayout>,
}

/// Solve `tree` over `area`, producing positioned leaves and splitters.
pub fn solve(tree: &DockTree, area: Size) -> Layout {
    let mut layout = Layout::default();
    let origin = Rect {
        x: 0.0,
        y: 0.0,
        w: area.w.max(0.0),
        h: area.h.max(0.0),
    };
    let mut path = Vec::new();
    solve_node(&tree.root, origin, &mut path, &mut layout);
    layout
}

fn solve_node(node: &DockNode, rect: Rect, path: &mut Vec<usize>, out: &mut Layout) {
    match node {
        DockNode::Leaf { tabs, selected } => {
            out.leaves.push(LeafLayout {
                path: path.clone(),
                rect,
                tabs: tabs.clone(),
                selected: *selected,
            });
        }
        DockNode::Split {
            orientation,
            children,
        } => {
            if children.is_empty() {
                return;
            }
            let horizontal = *orientation == Orientation::Horizontal;
            let extent = if horizontal { rect.w } else { rect.h };
            let gutters = children.len().saturating_sub(1) as f32 * SPLITTER_THICKNESS;
            let available = (extent - gutters).max(0.0);
            let total_weight: f32 = children
                .iter()
                .map(|c| c.weight)
                .sum::<f32>()
                .max(f32::EPSILON);

            let mut cursor = if horizontal { rect.x } else { rect.y };
            for (index, child) in children.iter().enumerate() {
                let size = available * (child.weight / total_weight);
                let child_rect = if horizontal {
                    Rect {
                        x: cursor,
                        y: rect.y,
                        w: size,
                        h: rect.h,
                    }
                } else {
                    Rect {
                        x: rect.x,
                        y: cursor,
                        w: rect.w,
                        h: size,
                    }
                };

                path.push(index);
                solve_node(&child.node, child_rect, path, out);
                path.pop();

                cursor += size;

                // Emit a gutter after every child except the last.
                if index + 1 < children.len() {
                    let gutter_rect = if horizontal {
                        Rect {
                            x: cursor,
                            y: rect.y,
                            w: SPLITTER_THICKNESS,
                            h: rect.h,
                        }
                    } else {
                        Rect {
                            x: rect.x,
                            y: cursor,
                            w: rect.w,
                            h: SPLITTER_THICKNESS,
                        }
                    };
                    out.splitters.push(SplitterLayout {
                        split_path: path.clone(),
                        gutter: index,
                        rect: gutter_rect,
                        vertical: horizontal,
                        axis_origin: if horizontal { rect.x } else { rect.y },
                        axis_available: available,
                    });
                    cursor += SPLITTER_THICKNESS;
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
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
                w: 1000.0,
                h: 600.0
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
        assert!((layout.leaves[0].rect.w - 100.0).abs() < 1e-4);
        assert!((layout.leaves[1].rect.w - 100.0).abs() < 1e-4);
        // The gutter sits between them and is full height.
        let g = &layout.splitters[0];
        assert!((g.rect.x - 100.0).abs() < 1e-4);
        assert!((g.rect.w - SPLITTER_THICKNESS).abs() < 1e-4);
        assert!((g.rect.h - 100.0).abs() < 1e-4);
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
                DockNode::split(
                    Orientation::Vertical,
                    vec![DockNode::leaf("b"), DockNode::leaf("c")],
                ),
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
        assert!(b.rect.y + b.rect.h <= c.rect.y + 1e-3, "b sits above c");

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
                other => panic!(
                    "path {:?} did not resolve to its leaf: {other:?}",
                    leaf.path
                ),
            }
        }
    }

    #[test]
    fn weights_drive_proportional_sizes() {
        let mut tree = DockTree::new(DockNode::split(
            Orientation::Horizontal,
            vec![DockNode::leaf("a"), DockNode::leaf("b")],
        ));
        tree.set_split_boundary(&[], 0, 0.75, 0.1, 0.1); // a: 0.75, b: 0.25
        let layout = solve(&tree, area(404.0, 100.0)); // 400 usable
        let a = layout.leaves.iter().find(|l| l.tabs == ["a"]).unwrap();
        let b = layout.leaves.iter().find(|l| l.tabs == ["b"]).unwrap();
        assert!((a.rect.w - 300.0).abs() < 1e-3);
        assert!((b.rect.w - 100.0).abs() < 1e-3);
    }
}
