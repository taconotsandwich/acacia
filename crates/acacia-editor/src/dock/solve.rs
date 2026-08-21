//! The dock layout solver: tree -> pixel rectangles.
//!
//! [`solve`] walks the [`DockTree`] over a given area and emits a flat list of
//! positioned leaf rectangles and splitter (gutter) rectangles. The frontend
//! renders these as absolutely-positioned lists; the `path` on each entry lets
//! the frontend bindings resolve a clicked tab, dragged gutter, or drop target
//! back to a tree location. Pure and unit-testable — no frontend or GPU.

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
#[path = "../tests/dock/solve/mod.rs"]
mod tests;
