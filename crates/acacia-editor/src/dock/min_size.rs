use crate::panels::PanelRole;

use super::model::{DockNode, DockTree, Orientation, SplitBounds};
use super::registry;
use super::solve::{Layout, SPLITTER_THICKNESS};

/// Fallback minimum leaf extent (px) when a leaf has no known panel role.
pub const FALLBACK_MIN_LEAF_PX: f32 = 80.0;

#[derive(Clone, Copy, Debug, Default)]
pub struct PanelSizeBounds {
    pub role: Option<PanelRole>,
    pub min_size: Option<[f32; 2]>,
    pub max_size: Option<[Option<f32>; 2]>,
}

pub fn splitter_bounds<F>(
    tree: &DockTree,
    layout: &Layout,
    split_path: &[usize],
    gutter: usize,
    vertical: bool,
    panel_bounds: F,
) -> Option<SplitBounds>
where
    F: Fn(&str) -> PanelSizeBounds,
{
    let DockNode::Split { children, .. } = tree.node_at(split_path)? else {
        return None;
    };
    if gutter + 1 >= children.len() {
        return None;
    }
    let left_min = node_min_extent(&children[gutter].node, vertical, &panel_bounds);
    let right_min = node_min_extent(&children[gutter + 1].node, vertical, &panel_bounds);
    let left_max = node_max_extent(&children[gutter].node, vertical, &panel_bounds);
    let right_max = node_max_extent(&children[gutter + 1].node, vertical, &panel_bounds);
    let axis = layout
        .splitters
        .iter()
        .find(|sp| sp.split_path == split_path && sp.gutter == gutter)?
        .axis_available;
    if axis <= f32::EPSILON {
        return None;
    }
    Some(SplitBounds {
        min_before: (left_min / axis).clamp(0.0, 1.0),
        min_after: (right_min / axis).clamp(0.0, 1.0),
        max_before: left_max.map(|px| (px / axis).clamp(0.0, 1.0)),
        max_after: right_max.map(|px| (px / axis).clamp(0.0, 1.0)),
    })
}

fn axis_min(min_size: Option<[f32; 2]>, vertical_splitter: bool) -> Option<f32> {
    let min = min_size?;
    let value = if vertical_splitter { min[0] } else { min[1] };
    (value.is_finite() && value > 0.0).then_some(value)
}

fn axis_max(max_size: Option<[Option<f32>; 2]>, vertical_splitter: bool) -> Option<f32> {
    let max = max_size?;
    let value = if vertical_splitter { max[0]? } else { max[1]? };
    (value.is_finite() && value > 0.0).then_some(value)
}

fn leaf_min_extent<F>(tabs: &[String], vertical_splitter: bool, panel_bounds: &F) -> f32
where
    F: Fn(&str) -> PanelSizeBounds,
{
    let mut min_px: Option<f32> = None;
    for tab in tabs {
        let bounds = panel_bounds(tab);
        let tab_min = axis_min(bounds.min_size, vertical_splitter).or_else(|| {
            bounds.role.map(|role| {
                if vertical_splitter {
                    registry::role_min_width(role)
                } else {
                    registry::role_min_height(role)
                }
            })
        });
        if let Some(value) = tab_min {
            min_px = Some(min_px.map_or(value, |current| current.max(value)));
        }
    }
    min_px.unwrap_or(FALLBACK_MIN_LEAF_PX)
}

fn node_min_extent<F>(node: &DockNode, vertical_splitter: bool, panel_bounds: &F) -> f32
where
    F: Fn(&str) -> PanelSizeBounds,
{
    match node {
        DockNode::Leaf { tabs, .. } => leaf_min_extent(tabs, vertical_splitter, panel_bounds),
        DockNode::Split { orientation, children } => {
            let same_axis = (*orientation == Orientation::Horizontal) == vertical_splitter;
            if same_axis {
                let gutters = children.len().saturating_sub(1) as f32 * SPLITTER_THICKNESS;
                let sum: f32 = children
                    .iter()
                    .map(|child| node_min_extent(&child.node, vertical_splitter, panel_bounds))
                    .sum();
                sum + gutters
            } else {
                children
                    .iter()
                    .map(|child| node_min_extent(&child.node, vertical_splitter, panel_bounds))
                    .fold(FALLBACK_MIN_LEAF_PX, f32::max)
            }
        }
    }
}

fn node_max_extent<F>(node: &DockNode, vertical_splitter: bool, panel_bounds: &F) -> Option<f32>
where
    F: Fn(&str) -> PanelSizeBounds,
{
    match node {
        DockNode::Leaf { tabs, selected } => {
            let tab = tabs.get(*selected)?;
            let max_px = axis_max(panel_bounds(tab).max_size, vertical_splitter)?;
            let min_px = leaf_min_extent(tabs, vertical_splitter, panel_bounds);
            Some(max_px.max(min_px))
        }
        DockNode::Split { orientation, children } => {
            let same_axis = (*orientation == Orientation::Horizontal) == vertical_splitter;
            if same_axis {
                let mut sum = 0.0_f32;
                for child in children {
                    sum += node_max_extent(&child.node, vertical_splitter, panel_bounds)?;
                }
                let gutters = children.len().saturating_sub(1) as f32 * SPLITTER_THICKNESS;
                Some(sum + gutters)
            } else {
                children
                    .iter()
                    .filter_map(|child| node_max_extent(&child.node, vertical_splitter, panel_bounds))
                    .reduce(f32::min)
            }
        }
    }
}
