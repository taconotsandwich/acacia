//! The dock layout solver: tree -> pixel rectangles.
//!
//! [`solve`] walks the [`DockTree`] over a given area and emits a flat list of
//! positioned leaf rectangles and splitter (gutter) rectangles. The frontend
//! renders these as absolutely-positioned lists; the `path` on each entry lets
//! the frontend bindings resolve a clicked tab, dragged gutter, or drop target
//! back to a tree location. Pure and unit-testable — no frontend or GPU.

use acacia_core::Rect;

use super::model::{DockNode, DockTree, Orientation};

/// Gutter thickness in logical pixels between split children.
pub const SPLITTER_THICKNESS: f32 = 4.0;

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
    solve_with_min(tree, area, |_| None)
}

/// Solve `tree` over `area`, enforcing per-panel minimum sizes returned by
/// `panel_min_size` when space permits (scaling proportionally if minimums
/// exceed the available extent).
pub fn solve_with_min<F>(tree: &DockTree, area: Size, panel_min_size: F) -> Layout
where
    F: Fn(&str) -> Option<[f32; 2]>,
{
    let mut layout = Layout::default();
    let origin = Rect {
        x: 0.0,
        y: 0.0,
        width: area.w.max(0.0),
        height: area.h.max(0.0),
    };
    let mut path = Vec::new();
    solve_node(&tree.root, origin, &mut path, &mut layout, &panel_min_size);
    layout
}

fn node_min_extent<F>(node: &DockNode, horizontal: bool, panel_min_size: &F) -> f32
where
    F: Fn(&str) -> Option<[f32; 2]>,
{
    match node {
        DockNode::Leaf { tabs, .. } => tabs
            .iter()
            .filter_map(|tab| panel_min_size(tab))
            .map(|min| if horizontal { min[0] } else { min[1] })
            .filter(|value| value.is_finite() && *value > 0.0)
            .fold(0.0_f32, f32::max),
        DockNode::Split { orientation, children } => {
            let same_axis = (*orientation == Orientation::Horizontal) == horizontal;
            if same_axis {
                let child_sum: f32 = children
                    .iter()
                    .map(|child| node_min_extent(&child.node, horizontal, panel_min_size))
                    .sum();
                if child_sum > 0.0 {
                    let gutters = children.len().saturating_sub(1) as f32 * SPLITTER_THICKNESS;
                    child_sum + gutters
                } else {
                    0.0
                }
            } else {
                children
                    .iter()
                    .map(|child| node_min_extent(&child.node, horizontal, panel_min_size))
                    .fold(0.0_f32, f32::max)
            }
        }
    }
}

fn distribute_sizes(available: f32, weights: &[f32], mins: &[f32]) -> Vec<f32> {
    let count = weights.len();
    if count == 0 {
        return Vec::new();
    }
    let total_weight: f32 = weights.iter().copied().sum::<f32>().max(f32::EPSILON);
    if available <= 0.0 || mins.iter().all(|&min| min <= 0.0) {
        return weights.iter().map(|&w| available * (w / total_weight)).collect();
    }
    let total_min: f32 = mins.iter().copied().sum();
    if total_min >= available {
        let scale = available / total_min;
        return mins.iter().map(|&min| min * scale).collect();
    }

    let mut locked = vec![false; count];
    let mut sizes = vec![0.0_f32; count];
    loop {
        let locked_sum: f32 = sizes
            .iter()
            .zip(&locked)
            .filter_map(|(&size, &is_locked)| is_locked.then_some(size))
            .sum();
        let remaining = (available - locked_sum).max(0.0);
        let unlocked_weight: f32 = weights
            .iter()
            .zip(&locked)
            .filter_map(|(&weight, &is_locked)| (!is_locked).then_some(weight))
            .sum();
        let unlocked_count = locked.iter().filter(|&&is_locked| !is_locked).count();
        let mut newly_locked = false;
        for index in 0..count {
            if locked[index] {
                continue;
            }
            let share = if unlocked_weight > f32::EPSILON {
                remaining * (weights[index] / unlocked_weight)
            } else if unlocked_count > 0 {
                remaining / unlocked_count as f32
            } else {
                0.0
            };
            if share < mins[index] {
                sizes[index] = mins[index];
                locked[index] = true;
                newly_locked = true;
            } else {
                sizes[index] = share;
            }
        }
        if !newly_locked {
            break;
        }
    }
    sizes
}

fn solve_node<F>(node: &DockNode, rect: Rect, path: &mut Vec<usize>, out: &mut Layout, panel_min_size: &F)
where
    F: Fn(&str) -> Option<[f32; 2]>,
{
    match node {
        DockNode::Leaf { tabs, selected } => {
            out.leaves.push(LeafLayout {
                path: path.clone(),
                rect,
                tabs: tabs.clone(),
                selected: *selected,
            });
        }
        DockNode::Split { orientation, children } => {
            if children.is_empty() {
                return;
            }
            let horizontal = *orientation == Orientation::Horizontal;
            let extent = if horizontal { rect.width } else { rect.height };
            let gutters = children.len().saturating_sub(1) as f32 * SPLITTER_THICKNESS;
            let available = (extent - gutters).max(0.0);
            let weights: Vec<f32> = children.iter().map(|child| child.weight).collect();
            let mins: Vec<f32> = children
                .iter()
                .map(|child| node_min_extent(&child.node, horizontal, panel_min_size))
                .collect();
            let sizes = distribute_sizes(available, &weights, &mins);

            let mut cursor = if horizontal { rect.x } else { rect.y };
            for (index, (child, size)) in children.iter().zip(sizes).enumerate() {
                let child_rect = if horizontal {
                    Rect {
                        x: cursor,
                        y: rect.y,
                        width: size,
                        height: rect.height,
                    }
                } else {
                    Rect {
                        x: rect.x,
                        y: cursor,
                        width: rect.width,
                        height: size,
                    }
                };

                path.push(index);
                solve_node(&child.node, child_rect, path, out, panel_min_size);
                path.pop();

                cursor += size;

                // Emit a gutter after every child except the last.
                if index + 1 < children.len() {
                    let gutter_rect = if horizontal {
                        Rect {
                            x: cursor,
                            y: rect.y,
                            width: SPLITTER_THICKNESS,
                            height: rect.height,
                        }
                    } else {
                        Rect {
                            x: rect.x,
                            y: cursor,
                            width: rect.width,
                            height: SPLITTER_THICKNESS,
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
