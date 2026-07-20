//! The live dock state and the mutate -> solve -> push loop.
//!
//! [`DockState`] owns the [`DockTree`] and the last solved [`Layout`]. The Slint
//! side talks in solve-order indices (which leaf, which splitter); this layer
//! resolves those back to tree paths through the cached layout, applies the
//! mutation, re-solves against the current area, and pushes fresh
//! [`LeafSlot`]/[`SplitterSlot`] models into the [`crate::EditorBridge`] global.

use std::{collections::HashMap, path::PathBuf, rc::Rc};

use acacia_paths::AcaciaPaths;
use slint::VecModel;

use super::model::DockTree;
use super::registry::{self, PanelRole, Region};
use super::solve::{Layout, Size};
use crate::{LeafSlot, SplitterSlot, WindowMenuEntry};

#[path = "bind/descriptors.rs"]
mod descriptors;
#[path = "bind/hit_testing.rs"]
mod hit_testing;
#[path = "bind/model_push.rs"]
mod model_push;
#[path = "bind/panels.rs"]
mod panels;
#[path = "bind/project.rs"]
mod project;
#[path = "bind/splitters.rs"]
mod splitters;

/// Height (px) of a leaf's tab strip, mirroring `Theme.tab-height` in the UI. The
/// solved leaf rect includes the strip; panel-tab drop zones are classified within
/// the BODY below it (where a panel actually mounts), so the strip is subtracted.
const TAB_STRIP_PX: f32 = 34.0;

/// Live dock layout state. Kept in its own `RefCell` (separate from the editor
/// host) so a dock mutation never transitively needs the host borrow.
pub struct DockState {
    tree: DockTree,
    floating: Vec<String>,
    /// The leaf path + tab index a panel occupied just before it was floated,
    /// keyed by panel id. `float_panel` records it; `dock_floating_panel`
    /// consumes it (falling back to the generic `open_panel` heuristic when the
    /// leaf no longer exists) so a redock restores the panel's original tab
    /// position instead of always appending it to the end (finding E26).
    floating_origin: HashMap<String, (Vec<usize>, usize)>,
    available_builtin_panels: registry::PanelAvailability,
    managed_panels: Vec<ManagedPanelDescriptor>,
    area: Size,
    /// The dock area's window-relative origin (logical px), reported by the dock
    /// region in the UI. Panel-tab drags arrive in window coordinates (from each
    /// tab's `absolute-position`); subtracting this origin converts them to the
    /// dock-area coordinate space the solved leaf rects live in.
    area_origin: (f32, f32),
    /// Last solved layout, used to resolve Slint's solve-order indices back to
    /// tree paths before the next mutation.
    layout: Layout,
    /// Project root the layout is persisted under; `None` disables persistence
    /// (e.g. in tests).
    layout_root: Option<PathBuf>,
    user_paths: Option<AcaciaPaths>,
    leaf_model: Rc<VecModel<LeafSlot>>,
    splitter_model: Rc<VecModel<SplitterSlot>>,
    window_menu_model: Rc<VecModel<WindowMenuEntry>>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManagedPanelDescriptor {
    pub id: String,
    pub title: String,
    pub closable: bool,
    pub role: PanelRole,
    pub default_region: Region,
    pub default_floating: bool,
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
            tree: registry::default_tree(),
            floating: Vec::new(),
            floating_origin: HashMap::new(),
            available_builtin_panels: registry::PanelAvailability::all(),
            managed_panels: Vec::new(),
            area: Size { w: 0.0, h: 0.0 },
            area_origin: (0.0, 0.0),
            layout: Layout::default(),
            layout_root: None,
            user_paths,
            leaf_model: Rc::new(VecModel::default()),
            splitter_model: Rc::new(VecModel::default()),
            window_menu_model: Rc::new(VecModel::default()),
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
        self.tree.is_mounted(registry::VIEWPORT)
            || self.tree.is_mounted(registry::ASSET_PREVIEW)
            || self.tree.is_mounted(registry::GAME_VIEW)
            || self.is_floating(registry::VIEWPORT)
            || self.is_floating(registry::ASSET_PREVIEW)
            || self.is_floating(registry::GAME_VIEW)
    }

    pub fn is_viewport_visible(&self) -> bool {
        self.tree.is_selected(registry::VIEWPORT) || self.is_floating(registry::VIEWPORT)
    }

    pub fn is_game_view_visible(&self) -> bool {
        self.tree.is_selected(registry::GAME_VIEW) || self.is_floating(registry::GAME_VIEW)
    }

    pub fn is_asset_preview_visible(&self) -> bool {
        self.tree.is_selected(registry::ASSET_PREVIEW) || self.is_floating(registry::ASSET_PREVIEW)
    }

    pub fn selected_hierarchy_context(&self) -> Option<&'static str> {
        self.layout
            .leaves
            .iter()
            .filter_map(|leaf| leaf.tabs.get(leaf.selected))
            .find_map(|panel| match panel.as_str() {
                registry::WORLD_HIERARCHY => Some("world"),
                _ => None,
            })
    }

    /// Whether the profiler panel is currently docked.
    #[cfg(test)]
    pub fn is_profiler_mounted(&self) -> bool {
        self.tree.is_mounted(registry::PROFILER) || self.is_floating(registry::PROFILER)
    }

    pub fn is_profiler_visible(&self) -> bool {
        self.tree.is_selected(registry::PROFILER) || self.is_floating(registry::PROFILER)
    }

    pub fn is_floating(&self, panel: &str) -> bool {
        self.floating.iter().any(|floating| floating == panel)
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
        if registry::is_known(panel) {
            registry::short_title_for(panel).to_string()
        } else {
            self.title_for(panel)
        }
    }
}

#[cfg(test)]
#[path = "bind/tests/mod.rs"]
mod tests;
