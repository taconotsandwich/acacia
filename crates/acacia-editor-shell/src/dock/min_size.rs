use acacia_editor::panels::PanelRole;

use super::model::{DockNode, DockTree};
use super::registry;
use super::solve::Layout;

/// Fallback minimum leaf extent (px) when a leaf has no known panel role.
pub(super) const FALLBACK_MIN_LEAF_PX: f32 = 80.0;

pub(super) fn splitter_min_fractions<F>(
    tree: &DockTree,
    layout: &Layout,
    split_path: &[usize],
    gutter: usize,
    vertical: bool,
    panel_role: F,
) -> Option<(f32, f32)>
where
    F: Fn(&str) -> Option<PanelRole>,
{
    let DockNode::Split { children, .. } = tree.node_at(split_path)? else {
        return None;
    };
    if gutter + 1 >= children.len() {
        return None;
    }
    let left = node_min_extent(&children[gutter].node, vertical, &panel_role);
    let right = node_min_extent(&children[gutter + 1].node, vertical, &panel_role);
    let axis = layout
        .splitters
        .iter()
        .find(|sp| sp.split_path == split_path && sp.gutter == gutter)?
        .axis_available;
    Some((
        (left / axis).clamp(0.0, 0.49),
        (right / axis).clamp(0.0, 0.49),
    ))
}

fn node_min_extent<F>(node: &DockNode, vertical_splitter: bool, panel_role: &F) -> f32
where
    F: Fn(&str) -> Option<PanelRole>,
{
    match node {
        DockNode::Leaf { tabs, .. } => {
            let role = tabs.iter().find_map(|tab| panel_role(tab));
            match role {
                Some(role) if vertical_splitter => registry::role_min_width(role),
                Some(role) => registry::role_min_height(role),
                None => FALLBACK_MIN_LEAF_PX,
            }
        }
        DockNode::Split { children, .. } => children
            .iter()
            .map(|child| node_min_extent(&child.node, vertical_splitter, panel_role))
            .fold(FALLBACK_MIN_LEAF_PX, f32::max),
    }
}
