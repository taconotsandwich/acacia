//! Dock-side panel policy: placement regions, role sizing floors, tab labels and
//! the factory layout.
//!
//! Panel identity and metadata -- ids, titles, short titles, roles, home regions,
//! closability and package ownership -- live in [`crate::panels`]. This module
//! only derives dock and frontend behavior from that registry; it does not
//! restate any of it.

use crate::panels::{self, PanelAvailability, PanelDescriptor, PanelRegion, PanelRole};

use super::model::{DockChild, DockNode, DockTree, Orientation};

/// A coarse home region, used to place a panel when it is opened from the Window
/// menu without an explicit drop target. Wider than the registry's
/// [`PanelRegion`]: managed (project-declared) windows may ask to land at the
/// top, which no built-in panel does.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Region {
    Left,
    Top,
    Center,
    Right,
    Bottom,
}

impl From<PanelRegion> for Region {
    fn from(region: PanelRegion) -> Self {
        match region {
            PanelRegion::Left => Region::Left,
            PanelRegion::Center => Region::Center,
            PanelRegion::Right => Region::Right,
            PanelRegion::Bottom => Region::Bottom,
        }
    }
}

/// The registered panels this project can show, in registry (Window menu) order.
pub fn descriptors_for_availability(availability: &PanelAvailability) -> Vec<&'static PanelDescriptor> {
    panels::PANELS
        .iter()
        .filter(|descriptor| availability.contains(descriptor.id))
        .collect()
}

/// Display title for a panel id, falling back to the id itself.
pub fn title_for(id: &str) -> &str {
    panels::descriptor(id).map(|descriptor| descriptor.title).unwrap_or(id)
}

/// Short label for cramped dock tabs. Full titles are still used in tooltips and
/// menus; this only keeps tab strips readable when a tiled window is narrow.
pub fn short_title_for(id: &str) -> &str {
    panels::descriptor(id)
        .map(|descriptor| descriptor.short_title)
        .unwrap_or(id)
}

/// Whether `id` is a registered panel. `PanelBody` carries one dispatch arm per
/// registered panel and cannot query the registry from the frontend, so this is what
/// decides between a real panel body and the id-only placeholder: a
/// project-declared panel, or a panel id left over in a persisted layout, has no
/// component of its own.
pub fn is_registered_panel(id: &str) -> bool {
    panels::descriptor(id).is_some()
}

pub fn role_for(id: &str) -> Option<PanelRole> {
    panels::descriptor(id).map(|descriptor| descriptor.role)
}

pub fn role_for_region(region: Region) -> PanelRole {
    match region {
        Region::Left => PanelRole::Structure,
        Region::Top | Region::Bottom => PanelRole::Tool,
        Region::Center => PanelRole::Render,
        Region::Right => PanelRole::Inspector,
    }
}

pub fn role_min_width(role: PanelRole) -> f32 {
    match role {
        PanelRole::Structure => 200.0,
        PanelRole::Render => 320.0,
        PanelRole::Tool => 300.0,
        PanelRole::Inspector => 260.0,
    }
}

pub fn role_min_height(role: PanelRole) -> f32 {
    match role {
        PanelRole::Structure => 160.0,
        PanelRole::Render => 260.0,
        PanelRole::Tool => 220.0,
        PanelRole::Inspector => 180.0,
    }
}

fn child(weight: f32, node: DockNode) -> DockChild {
    DockChild { weight, node }
}

/// Panels pinned to the front of their region's factory tab strip. Tab order
/// otherwise follows registry order, which lists Graph after Game View; the
/// factory layout instead tabs Graph directly after the Viewport.
const LEADING_TABS: &[&str] = &[panels::VIEWPORT, panels::GRAPH];

/// The available panels whose home is `region`, as one tab leaf.
fn region_leaf(availability: &PanelAvailability, region: PanelRegion) -> Option<DockNode> {
    let mut tabs: Vec<&'static str> = panels::PANELS
        .iter()
        .filter(|descriptor| descriptor.region == region && availability.contains(descriptor.id))
        .map(|descriptor| descriptor.id)
        .collect();
    tabs.sort_by_key(|id| {
        LEADING_TABS
            .iter()
            .position(|leading| leading == id)
            .unwrap_or(LEADING_TABS.len())
    });
    if tabs.is_empty() {
        None
    } else {
        Some(DockNode::leaf_tabs(tabs.into_iter().map(str::to_string).collect()))
    }
}

fn horizontal_root(children: Vec<DockChild>) -> DockTree {
    if children.len() == 1 {
        DockTree::new(children.into_iter().next().unwrap().node)
    } else {
        DockTree::new(DockNode::Split {
            orientation: Orientation::Horizontal,
            children,
        })
    }
}

pub const DEFAULT_LEFT_WIDTH: f32 = 296.0;
pub const DEFAULT_RIGHT_WIDTH: f32 = 340.0;
pub const DEFAULT_BOTTOM_HEIGHT: f32 = 236.0;
pub const TALL_BOTTOM_HEIGHT: f32 = 360.0;

pub fn is_tall_bottom_panel(panel: &str) -> bool {
    matches!(
        panel,
        panels::GRAPH | panels::TIMELINE | panels::PROFILER | panels::DEBUGGER | panels::INPUT_DEBUGGER
    )
}

/// The factory layout: the left-home panels stacked on the left, the center-home
/// render panels over the bottom-home tool panels in the middle, and the
/// right-home Inspector on the right.
pub fn default_tree() -> DockTree {
    default_tree_for_availability(&PanelAvailability::all())
}

pub fn default_tree_for_availability(availability: &PanelAvailability) -> DockTree {
    let left = region_leaf(availability, PanelRegion::Left);
    let render = region_leaf(availability, PanelRegion::Center);
    let tools = region_leaf(availability, PanelRegion::Bottom);
    let right = region_leaf(availability, PanelRegion::Right);

    let center = match (render, tools) {
        (Some(render), Some(tools)) => Some(DockNode::Split {
            orientation: Orientation::Vertical,
            children: vec![child(0.64, render), child(0.36, tools)],
        }),
        (Some(render), None) => Some(render),
        (None, Some(tools)) => Some(tools),
        (None, None) => None,
    };

    let mut children = Vec::new();
    if let Some(left) = left {
        children.push(child(0.23, left));
    }
    if let Some(center) = center {
        children.push(child(0.50, center));
    }
    if let Some(right) = right {
        children.push(child(0.27, right));
    }
    horizontal_root(children)
}

#[cfg(test)]
#[path = "../tests/dock/registry/mod.rs"]
mod tests;
