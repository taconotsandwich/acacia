use std::{
    collections::{BTreeMap, HashMap},
    path::PathBuf,
};

use crate::panels::{ASSET_PREVIEW, GAME_VIEW, PROFILER, PanelAvailability, PanelRole, VIEWPORT, WORLD_HIERARCHY};
use acacia_paths::AcaciaPaths;

use super::model::{DockNode, DockTree};
use super::registry::{self, Region};
use super::solve::{Layout, Size};

#[path = "controller/descriptors.rs"]
mod descriptors;
#[path = "controller/drag.rs"]
mod drag;
pub use drag::{DockWindow, PanelDrag, PanelDrop};
#[path = "controller/hit_testing.rs"]
mod hit_testing;
#[path = "controller/projection.rs"]
mod projection;
pub use projection::{DockLeaf, DockTab, WindowMenuEntry};
#[path = "controller/panels.rs"]
mod panels;
#[path = "controller/project.rs"]
mod project;
#[path = "controller/splitters.rs"]
mod splitters;

/// Height (px) of a leaf's tab strip, mirroring `Theme.tab-height` in the UI. The
/// solved leaf rect includes the strip; panel-tab drop zones are classified within
/// the BODY below it (where a panel actually mounts), so the strip is subtracted.
const TAB_STRIP_PX: f32 = acacia_editor_theme::TAB_HEIGHT;

/// Live dock layout and persistence state, independent of native windows.
pub struct DockState {
    drag: Option<PanelDrag>,
    splitter_drag: Option<splitters::SplitterDrag>,
    tree: DockTree,
    floating: Vec<String>,
    /// The leaf path + tab index a panel occupied just before it was floated,
    /// keyed by panel id. `float_panel` records it; `dock_floating_panel`
    /// consumes it (falling back to the generic `open_panel` heuristic when the
    /// leaf no longer exists) so a redock restores the panel's original tab
    /// position instead of always appending it to the end (finding E26).
    floating_origin: HashMap<String, (Vec<usize>, usize)>,
    available_builtin_panels: PanelAvailability,
    managed_panels: Vec<ManagedPanelDescriptor>,
    auto_horizontal: bool,
    auto_vertical: bool,
    area: Size,
    /// The dock area's window-relative origin (logical px), reported by the dock
    /// region in the UI. Panel-tab drags arrive in window coordinates (from each
    /// tab's `absolute-position`); subtracting this origin converts them to the
    /// dock-area coordinate space the solved leaf rects live in.
    area_origin: (f32, f32),
    /// Last solved layout, used to resolve the frontend's solve-order indices back to
    /// tree paths before the next mutation.
    layout: Layout,
    /// Project root the layout is persisted under; `None` disables persistence
    /// (e.g. in tests).
    layout_root: Option<PathBuf>,
    user_paths: Option<AcaciaPaths>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ManagedPanelDescriptor {
    pub id: String,
    pub title: String,
    pub closable: bool,
    pub role: PanelRole,
    pub default_region: Region,
    pub default_floating: bool,
    pub min_size: Option<[f32; 2]>,
    pub max_size: Option<[Option<f32>; 2]>,
}

impl Default for DockState {
    fn default() -> Self {
        DockState::new()
    }
}

impl DockState {
    pub fn new() -> Self {
        Self::with_optional_paths(None)
    }

    pub fn with_paths(paths: AcaciaPaths) -> Self {
        Self::with_optional_paths(Some(paths))
    }

    fn with_optional_paths(user_paths: Option<AcaciaPaths>) -> Self {
        DockState {
            drag: None,
            splitter_drag: None,
            tree: registry::default_tree(),
            floating: Vec::new(),
            floating_origin: HashMap::new(),
            available_builtin_panels: PanelAvailability::all(),
            managed_panels: Vec::new(),
            auto_horizontal: true,
            auto_vertical: true,
            area: Size { w: 0.0, h: 0.0 },
            area_origin: (0.0, 0.0),
            layout: Layout::default(),
            layout_root: None,
            user_paths,
        }
    }

    /// Record a new dock-area size (re-solved on the next push).
    pub fn set_area(&mut self, w: f32, h: f32) {
        if w < 1.0 || h < 1.0 {
            return;
        }
        self.area = Size { w, h };
    }

    /// Record the dock area's window-relative origin (logical px). Panel-tab drags
    /// report window coordinates; this lets the drag handlers translate them into
    /// the dock-area space the solved leaf rects use.
    pub fn set_area_origin(&mut self, x: f32, y: f32) {
        self.area_origin = (x, y);
    }

    /// Convert a window-relative point to dock-area coordinates.
    pub fn window_to_area(&self, x: f32, y: f32) -> (f32, f32) {
        (x - self.area_origin.0, y - self.area_origin.1)
    }

    /// The dock area's window-relative origin (logical px). The inverse offset of
    /// [`DockState::window_to_area`], used to put a dock-area leaf rect back into
    /// window coordinates for the root-level drag overlay.
    pub fn area_origin(&self) -> (f32, f32) {
        self.area_origin
    }

    /// Whether the viewport panel is currently docked (gates the readback timer).
    pub fn is_viewport_mounted(&self) -> bool {
        self.tree.is_mounted(VIEWPORT)
            || self.tree.is_mounted(ASSET_PREVIEW)
            || self.tree.is_mounted(GAME_VIEW)
            || self.is_floating(VIEWPORT)
            || self.is_floating(ASSET_PREVIEW)
            || self.is_floating(GAME_VIEW)
    }

    pub fn is_viewport_visible(&self) -> bool {
        self.tree.is_selected(VIEWPORT) || self.is_floating(VIEWPORT)
    }

    pub fn is_game_view_visible(&self) -> bool {
        self.tree.is_selected(GAME_VIEW) || self.is_floating(GAME_VIEW)
    }

    pub fn is_asset_preview_visible(&self) -> bool {
        self.tree.is_selected(ASSET_PREVIEW) || self.is_floating(ASSET_PREVIEW)
    }

    pub fn selected_hierarchy_context(&self) -> Option<&'static str> {
        self.layout
            .leaves
            .iter()
            .filter_map(|leaf| leaf.tabs.get(leaf.selected))
            .find_map(|panel| match panel.as_str() {
                WORLD_HIERARCHY => Some("world"),
                _ => None,
            })
    }

    pub fn resolve(&mut self) {
        self.resolve_default_geometry();
        self.layout = super::solve::solve_with_min(&self.tree, self.area, |panel| self.panel_min_size(panel));
    }

    fn resolve_default_geometry(&mut self) {
        use super::model::Orientation;
        use super::solve::SPLITTER_THICKNESS;
        const MIN_CENTER_PX: f32 = 160.0;

        if self.area.w < 1.0 || self.area.h < 1.0 {
            return;
        }
        let managed_panels = &self.managed_panels;
        let panel_min_size = |id: &str| {
            managed_panels
                .iter()
                .find(|panel| panel.id == id)
                .and_then(|panel| panel.min_size)
        };
        if self.auto_horizontal
            && let DockNode::Split {
                orientation: Orientation::Horizontal,
                children,
            } = &mut self.tree.root
            && children.len() >= 2
        {
            let available = (self.area.w - children.len().saturating_sub(1) as f32 * SPLITTER_THICKNESS).max(0.0);
            let mut fixed_targets = vec![None; children.len()];
            for (index, child) in children.iter().enumerate() {
                if let DockNode::Leaf { tabs, .. } = &child.node {
                    let min_width = tabs
                        .iter()
                        .filter_map(|id| panel_min_size(id))
                        .map(|min| min[0])
                        .filter(|value| value.is_finite() && *value > 0.0)
                        .fold(0.0_f32, f32::max);
                    let is_left = tabs.iter().any(|id| {
                        crate::panels::descriptor(id).is_some_and(|d| d.region == crate::panels::PanelRegion::Left)
                    });
                    let is_right = tabs.iter().any(|id| {
                        crate::panels::descriptor(id).is_some_and(|d| d.region == crate::panels::PanelRegion::Right)
                    });
                    if index == 0 && is_left && !is_right {
                        fixed_targets[index] = Some(registry::DEFAULT_LEFT_WIDTH.max(min_width));
                    } else if index == children.len() - 1 && is_right && !is_left {
                        fixed_targets[index] = Some(registry::DEFAULT_RIGHT_WIDTH.max(min_width));
                    }
                }
            }
            let flex_count = fixed_targets.iter().filter(|target| target.is_none()).count();
            let raw_fixed: f32 = fixed_targets.iter().flatten().sum();
            if flex_count > 0 && raw_fixed > 0.0 && available > 0.0 {
                let min_center = (available * 0.25).max(MIN_CENTER_PX.min(available * 0.5));
                let max_fixed = (available - min_center).max(1.0);
                let scale = if raw_fixed > max_fixed {
                    max_fixed / raw_fixed
                } else {
                    1.0
                };
                let used_fixed = raw_fixed * scale;
                let flex_each = ((available - used_fixed) / flex_count as f32).max(1.0);
                for (child, target) in children.iter_mut().zip(fixed_targets) {
                    child.weight = match target {
                        Some(px) => (px * scale).max(1.0),
                        None => flex_each,
                    };
                }
                super::model::renormalize(children);
            }
        }
        if self.auto_vertical {
            let vertical_target = match &mut self.tree.root {
                DockNode::Split {
                    orientation: Orientation::Vertical,
                    children,
                } => Some(children),
                DockNode::Split {
                    orientation: Orientation::Horizontal,
                    children,
                } => children.iter_mut().find_map(|child| match &mut child.node {
                    DockNode::Split {
                        orientation: Orientation::Vertical,
                        children,
                    } => Some(children),
                    DockNode::Leaf { .. } | DockNode::Split { .. } => None,
                }),
                DockNode::Leaf { .. } => None,
            };
            if let Some(children) = vertical_target
                && children.len() == 2
                && let DockNode::Leaf { tabs, selected } = &children[1].node
            {
                let selected_panel = tabs.get(*selected).map(String::as_str).unwrap_or("");
                let min_height = tabs
                    .iter()
                    .filter_map(|id| panel_min_size(id))
                    .map(|min| min[1])
                    .filter(|value| value.is_finite() && *value > 0.0)
                    .fold(0.0_f32, f32::max);
                let desired_bottom = if registry::is_tall_bottom_panel(selected_panel) {
                    registry::TALL_BOTTOM_HEIGHT
                } else {
                    registry::DEFAULT_BOTTOM_HEIGHT
                }
                .max(min_height);
                let available = (self.area.h - SPLITTER_THICKNESS).max(0.0);
                if available > 1.0 {
                    let min_top = (available * 0.25).max(MIN_CENTER_PX.min(available * 0.5));
                    let bottom_h = desired_bottom.min((available - min_top).max(1.0)).max(1.0);
                    let top_h = (available - bottom_h).max(1.0);
                    children[0].weight = top_h;
                    children[1].weight = bottom_h;
                    super::model::renormalize(children);
                }
            }
        }
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    pub fn tree(&self) -> &DockTree {
        &self.tree
    }

    /// Whether the profiler panel is currently docked.
    #[cfg(test)]
    pub fn is_profiler_mounted(&self) -> bool {
        self.tree.is_mounted(PROFILER) || self.is_floating(PROFILER)
    }

    pub fn is_profiler_visible(&self) -> bool {
        self.tree.is_selected(PROFILER) || self.is_floating(PROFILER)
    }

    pub fn is_floating(&self, panel: &str) -> bool {
        self.floating.iter().any(|floating| floating == panel)
    }

    pub fn is_panel_visible(&self, panel: &str) -> bool {
        self.tree.is_selected(panel) || self.is_floating(panel)
    }

    pub fn mounted_extension_panels(&self) -> Vec<String> {
        self.managed_panels
            .iter()
            .filter(|panel| self.is_panel_mounted(&panel.id))
            .map(|panel| panel.id.clone())
            .collect()
    }

    /// Every mounted non-builtin panel (docked or floating), including dormant
    /// tabs of extensions that have not loaded yet.
    pub fn mounted_non_builtin_panels(&self) -> Vec<String> {
        let mut ids = self.tree.mounted_panels();
        ids.extend(self.floating.iter().cloned());
        ids.retain(|id| crate::panels::descriptor(id).is_none());
        ids
    }

    pub fn is_panel_mounted(&self, panel: &str) -> bool {
        self.tree.is_mounted(panel) || self.is_floating(panel)
    }

    pub fn title_for(&self, panel: &str) -> String {
        self.descriptor_for(panel)
            .map(|descriptor| descriptor.title.to_string())
            .unwrap_or_else(|| panel.to_string())
    }

    pub fn short_title_for(&self, panel: &str) -> String {
        if crate::panels::descriptor(panel).is_some() {
            registry::short_title_for(panel).to_string()
        } else {
            self.title_for(panel)
        }
    }

    pub fn panel_min_size(&self, panel: &str) -> Option<[f32; 2]> {
        self.descriptor_for(panel).and_then(|descriptor| descriptor.min_size)
    }

    pub fn panel_max_size(&self, panel: &str) -> Option<[Option<f32>; 2]> {
        self.descriptor_for(panel).and_then(|descriptor| descriptor.max_size)
    }

    pub fn managed_min_sizes(&self) -> BTreeMap<String, [f32; 2]> {
        self.managed_panels
            .iter()
            .filter_map(|panel| panel.min_size.map(|min| (panel.id.clone(), min)))
            .collect()
    }
}

#[cfg(test)]
#[path = "../tests/dock/controller/mod.rs"]
mod tests;
