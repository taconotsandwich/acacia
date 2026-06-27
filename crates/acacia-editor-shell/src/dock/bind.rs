//! The live dock state and the mutate -> solve -> push loop.
//!
//! [`DockState`] owns the [`DockTree`] and the last solved [`Layout`]. The Slint
//! side talks in solve-order indices (which leaf, which splitter); this layer
//! resolves those back to tree paths through the cached layout, applies the
//! mutation, re-solves against the current area, and pushes fresh
//! [`LeafSlot`]/[`SplitterSlot`] models into the [`EditorBridge`] global.

use std::{path::PathBuf, rc::Rc};

use slint::{ComponentHandle, Model, ModelRc, SharedString, VecModel};

use super::model::{DockNode, DockTree, DropPosition, Side};
use super::persist;
use super::registry::{self, PanelRole, Region};
use super::solve::{self, Layout, LeafLayout, Size, SplitterLayout};
use crate::{EditorBridge, LeafSlot, MainWindow, SplitterSlot, TabSlot, WindowMenuEntry};

/// Fallback minimum leaf extent (px) when a leaf has no known panel role.
const FALLBACK_MIN_LEAF_PX: f32 = 80.0;

/// Height (px) of a leaf's tab strip, mirroring `Theme.tab-height` in the UI. The
/// solved leaf rect includes the strip; panel-tab drop zones are classified within
/// the BODY below it (where a panel actually mounts), so the strip is subtracted.
const TAB_STRIP_PX: f32 = 34.0;

/// Live dock layout state. Kept in its own `RefCell` (separate from the editor
/// host) so a dock mutation never transitively needs the host borrow.
pub struct DockState {
    tree: DockTree,
    floating: Vec<String>,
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

#[derive(Clone, Copy)]
struct PanelDescriptorView<'a> {
    id: &'a str,
    title: &'a str,
    closable: bool,
    role: PanelRole,
    default_region: Region,
    default_floating: bool,
}

impl Default for DockState {
    fn default() -> Self {
        DockState::new()
    }
}

impl DockState {
    pub fn new() -> Self {
        DockState {
            tree: registry::default_tree(),
            floating: Vec::new(),
            available_builtin_panels: registry::PanelAvailability::all(),
            managed_panels: Vec::new(),
            area: Size { w: 0.0, h: 0.0 },
            area_origin: (0.0, 0.0),
            layout: Layout::default(),
            layout_root: None,
            leaf_model: Rc::new(VecModel::default()),
            splitter_model: Rc::new(VecModel::default()),
            window_menu_model: Rc::new(VecModel::default()),
        }
    }

    /// Point persistence at a project root and restore any saved current-v1
    /// layout. Falls back to the factory tree when the saved file is absent or
    /// invalid.
    ///
    /// Panels saved as floating are restored into the `floating` set here; the
    /// caller recreates a real window for each (see [`DockState::floating_panels`]).
    pub fn bind_project(&mut self, project_root: PathBuf) {
        self.tree = registry::default_tree_for_availability(&self.available_builtin_panels);
        self.floating.clear();
        if let Some(restored) = persist::load(&project_root, &self.available_builtin_panels) {
            self.tree = restored.tree;
            self.floating = restored.floating;
        }
        self.select_default_panel();
        self.layout_root = Some(project_root);
    }

    pub fn set_panel_availability(&mut self, availability: registry::PanelAvailability) {
        self.available_builtin_panels = availability;
        self.tree = registry::default_tree_for_availability(&self.available_builtin_panels);
        self.floating.clear();
        self.select_default_panel();
    }

    pub fn set_managed_panels(&mut self, panels: Vec<ManagedPanelDescriptor>) {
        self.managed_panels = panels
            .into_iter()
            .filter(|panel| !registry::is_known(panel.id.as_str()))
            .collect();
    }

    /// The panels currently torn out into their own floating OS windows, in
    /// restore order. The startup path iterates this to recreate a window per
    /// restored float through the same wiring runtime floating uses.
    pub fn floating_panels(&self) -> Vec<String> {
        self.floating.clone()
    }

    /// Persist the current layout, if bound to a project. Best-effort: an I/O
    /// failure is logged but never blocks editing.
    pub fn save(&self) {
        if let Some(root) = &self.layout_root {
            if let Err(err) = persist::save(root, &self.tree, &self.floating) {
                eprintln!("acacia-editor-shell: failed to save dock layout: {err}");
                // Surface the persistence failure in the editor log too. This
                // call site has no window/host handle, so route through `tracing`,
                // which the ConsoleTracingLayer drains into the Log panel.
                tracing::error!("failed to save dock layout: {err}");
            }
        }
    }

    /// Reset to the factory layout (the Reset Layout menu action).
    pub fn reset(&mut self) {
        self.tree = registry::default_tree_for_availability(&self.available_builtin_panels);
        self.floating.clear();
        self.select_default_panel();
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

    pub fn select_panel(&mut self, panel: &str) -> bool {
        self.tree.select_panel(panel)
    }

    pub fn open_or_select_panel(&mut self, panel: &str) -> bool {
        if self.is_floating(panel) {
            return true;
        }
        if self.tree.is_mounted(panel) {
            return self.tree.select_panel(panel);
        }
        if !self.is_known_panel(panel) {
            return false;
        }
        self.open_panel(panel);
        self.tree.select_panel(panel)
    }

    /// Select tab `tab_index` in the leaf at solve-order `leaf_index`.
    pub fn select_tab(&mut self, leaf_index: usize, tab_index: usize) {
        if let Some(leaf) = self.layout.leaves.get(leaf_index) {
            let path = leaf.path.clone();
            self.tree.select_tab(&path, tab_index);
        }
    }

    /// Drag splitter `splitter_index` so its boundary follows `cursor` (px along
    /// the split's axis, dock-area coords).
    pub fn drag_splitter(&mut self, splitter_index: usize, cursor: f32) {
        if let Some(sp) = self.layout.splitters.get(splitter_index) {
            if sp.axis_available <= f32::EPSILON {
                return;
            }
            let fraction = ((cursor - sp.axis_origin) / sp.axis_available).clamp(0.0, 1.0);
            let min_fraction = self
                .splitter_min_fraction(sp.split_path.as_slice(), sp.gutter, sp.vertical)
                .unwrap_or((FALLBACK_MIN_LEAF_PX / sp.axis_available).clamp(0.0, 0.49));
            let split_path = sp.split_path.clone();
            let gutter = sp.gutter;
            self.tree
                .set_split_boundary(&split_path, gutter, fraction, min_fraction);
        }
    }

    /// Toggle a panel from the Window menu: close it if open (unless it is
    /// non-closable, like the viewport), otherwise open it.
    pub fn toggle_panel(&mut self, panel: &str) {
        if self.is_floating(panel) {
            self.floating.retain(|floating| floating != panel);
        } else if self.tree.is_mounted(panel) {
            let closable = self
                .descriptor_for(panel)
                .map(|descriptor| descriptor.closable)
                .unwrap_or(true);
            if closable {
                self.tree.close_panel(panel);
            }
        } else if self.is_known_panel(panel) {
            self.open_panel(panel);
        }
    }

    pub fn float_panel(&mut self, panel: &str) -> bool {
        if !self.is_known_panel(panel) || self.is_floating(panel) {
            return false;
        }
        self.tree.detach_panel(panel);
        self.tree.normalize();
        self.floating.push(panel.to_string());
        true
    }

    pub fn dock_floating_panel(&mut self, panel: &str) -> bool {
        if !self.is_floating(panel) {
            return false;
        }
        self.floating.retain(|floating| floating != panel);
        self.open_panel(panel);
        true
    }

    /// Open a currently-closed panel by adding it as a tab in a leaf near its
    /// home region, falling back to the first leaf.
    fn open_panel(&mut self, panel: &str) {
        let Some(descriptor) = self.descriptor_for(panel) else {
            return;
        };
        if descriptor.default_floating {
            if !self.is_floating(panel) {
                self.floating.push(panel.to_string());
            }
            return;
        }
        let default_region = descriptor.default_region;

        if let Some(target) = self.pick_same_role_target(descriptor.role) {
            self.tree.move_panel(panel, &target, DropPosition::Center);
            return;
        }

        match default_region {
            Region::Left => self.tree.insert_panel_at_root_edge(panel, Side::Left, 0.20),
            Region::Right => self
                .tree
                .insert_panel_at_root_edge(panel, Side::Right, 0.24),
            Region::Top => self.tree.insert_panel_at_root_edge(panel, Side::Top, 0.22),
            Region::Bottom => self
                .tree
                .insert_panel_at_root_edge(panel, Side::Bottom, 0.26),
            Region::Center => {
                let target = self
                    .tree
                    .leaf_paths()
                    .into_iter()
                    .next()
                    .unwrap_or_default();
                self.tree.move_panel(panel, &target, DropPosition::Center);
            }
        }
    }

    /// Choose a leaf already holding a panel of the same role.
    fn pick_same_role_target(&self, role: PanelRole) -> Option<Vec<usize>> {
        let paths = self.tree.leaf_paths();
        for path in &paths {
            if let Some(DockNode::Leaf { tabs, .. }) = self.tree.node_at(path) {
                let same_role = tabs.iter().any(|tab| {
                    self.descriptor_for(tab)
                        .map(|descriptor| descriptor.role == role)
                        .unwrap_or(false)
                });
                if same_role {
                    return Some(path.clone());
                }
            }
        }
        None
    }

    /// Drop a panel onto the leaf at solve-order `leaf_index`. `nx`/`ny` are the
    /// drop position normalized within the leaf body (0..1); the center adds a
    /// tab, an edge splits the leaf on that side.
    pub fn drop_panel(&mut self, leaf_index: usize, panel: &str, nx: f32, ny: f32) {
        if !self.is_known_panel(panel) || self.is_floating(panel) {
            return;
        }
        if let Some(leaf) = self.layout.leaves.get(leaf_index) {
            let path = leaf.path.clone();
            let position = super::model::drop_zone(nx, ny);
            if !self.can_drop_panel_on_leaf(panel, &path, position) {
                return;
            }
            self.tree.move_panel(panel, &path, position);
        }
    }

    /// Drop a panel onto the leaf at solve-order `leaf_index` at an already-resolved
    /// [`DropPosition`]. The hand-rolled drag computes the zone live (via
    /// [`DockState::hover_zone`]) for its preview, so the dropped handler reuses it
    /// rather than re-classifying from a normalized point.
    pub fn drop_panel_zone(&mut self, leaf_index: usize, panel: &str, position: DropPosition) {
        if !self.is_known_panel(panel) || self.is_floating(panel) {
            return;
        }
        if let Some(leaf) = self.layout.leaves.get(leaf_index) {
            let path = leaf.path.clone();
            if !self.can_drop_panel_on_leaf(panel, &path, position) {
                return;
            }
            self.tree.move_panel(panel, &path, position);
        }
    }

    /// Pixel hit-test: the solve-order index of the leaf whose solved rect
    /// contains the dock-area point (`x`, `y`), or `None` in a gutter / outside
    /// every leaf. Used by the hand-rolled panel-tab drag to find the drop target
    /// under the cursor (the leaf rects already exclude the splitter gutters).
    pub fn leaf_at(&self, x: f32, y: f32) -> Option<usize> {
        self.layout.leaves.iter().position(|leaf| {
            let r = &leaf.rect;
            x >= r.x && x < r.x + r.w && y >= r.y && y < r.y + r.h
        })
    }

    /// Non-mutating drop-zone classification for the leaf at solve-order
    /// `leaf_index`, given a dock-area point (`x`, `y`). The point is normalized
    /// within the leaf BODY (the rect below the tab strip, matching where a panel
    /// actually lands) and fed through [`super::model::drop_zone`] — so this agrees
    /// exactly with what [`DockState::drop_panel`] would do for the same cursor.
    /// Returns `None` for a bad index or a zero-area body.
    #[cfg(test)]
    pub fn hover_zone(&self, leaf_index: usize, x: f32, y: f32) -> Option<DropPosition> {
        self.hover_zone_for_panel(leaf_index, "", x, y)
    }

    pub fn hover_zone_for_panel(
        &self,
        leaf_index: usize,
        panel: &str,
        x: f32,
        y: f32,
    ) -> Option<DropPosition> {
        let leaf = self.layout.leaves.get(leaf_index)?;
        let r = &leaf.rect;
        let body_y = r.y + TAB_STRIP_PX;
        let body_h = r.h - TAB_STRIP_PX;
        if r.w <= f32::EPSILON || body_h <= f32::EPSILON {
            return None;
        }
        let nx = ((x - r.x) / r.w).clamp(0.0, 1.0);
        let ny = ((y - body_y) / body_h).clamp(0.0, 1.0);
        let position = super::model::drop_zone(nx, ny);
        if panel.is_empty() || self.can_drop_panel_on_leaf(panel, &leaf.path, position) {
            Some(position)
        } else {
            None
        }
    }

    /// The hovered leaf's solved rect (dock-area coords), for positioning the
    /// drag preview. `None` for a bad index.
    pub fn leaf_rect(&self, leaf_index: usize) -> Option<(f32, f32, f32, f32)> {
        let r = &self.layout.leaves.get(leaf_index)?.rect;
        Some((r.x, r.y, r.w, r.h))
    }

    /// Re-solve against the current area, caching the result for index
    /// resolution.
    fn resolve(&mut self) {
        self.layout = solve::solve(&self.tree, self.area);
    }

    /// Re-solve and push fresh leaf/splitter models into the bridge.
    pub fn push_models(&mut self, window: &MainWindow) {
        self.resolve();
        let bridge = window.global::<EditorBridge>();
        let leaves: Vec<LeafSlot> = self
            .layout
            .leaves
            .iter()
            .map(|leaf| self.leaf_slot(leaf))
            .collect();
        let splitters: Vec<SplitterSlot> =
            self.layout.splitters.iter().map(splitter_slot).collect();
        replace_model_rows(&self.leaf_model, leaves);
        replace_model_rows(&self.splitter_model, splitters);
        bridge.set_dock_leaves(ModelRc::from(Rc::clone(&self.leaf_model)));
        bridge.set_dock_splitters(ModelRc::from(Rc::clone(&self.splitter_model)));

        // Refresh the Window menu's open-state alongside the layout.
        replace_model_rows(&self.window_menu_model, self.window_menu_entries());
        bridge.set_window_menu(ModelRc::from(Rc::clone(&self.window_menu_model)));
    }

    fn is_known_panel(&self, panel: &str) -> bool {
        self.descriptor_for(panel).is_some()
    }

    fn select_default_panel(&mut self) {
        for panel in [
            registry::VIEWPORT,
            registry::ASSET_PREVIEW,
            registry::GAME_VIEW,
            registry::ASSETS,
            registry::WORLD_HIERARCHY,
        ] {
            if self.tree.select_panel(panel) {
                return;
            }
        }
    }

    fn descriptor_for<'a>(&'a self, id: &str) -> Option<PanelDescriptorView<'a>> {
        registry::descriptor(id)
            .filter(|descriptor| self.available_builtin_panels.contains(descriptor.id))
            .map(|descriptor| PanelDescriptorView {
                id: descriptor.id,
                title: descriptor.title,
                closable: descriptor.closable,
                role: descriptor.role,
                default_region: descriptor.default_region,
                default_floating: false,
            })
            .or_else(|| {
                self.managed_panels
                    .iter()
                    .find(|descriptor| descriptor.id == id)
                    .map(|descriptor| PanelDescriptorView {
                        id: descriptor.id.as_str(),
                        title: descriptor.title.as_str(),
                        closable: descriptor.closable,
                        role: descriptor.role,
                        default_region: descriptor.default_region,
                        default_floating: descriptor.default_floating,
                    })
            })
    }

    fn descriptors_for_menu(&self) -> Vec<PanelDescriptorView<'_>> {
        let mut descriptors =
            registry::descriptors_for_availability(&self.available_builtin_panels)
                .iter()
                .map(|descriptor| PanelDescriptorView {
                    id: descriptor.id,
                    title: descriptor.title,
                    closable: descriptor.closable,
                    role: descriptor.role,
                    default_region: descriptor.default_region,
                    default_floating: false,
                })
                .collect::<Vec<_>>();
        let mut managed = self
            .managed_panels
            .iter()
            .map(|descriptor| PanelDescriptorView {
                id: descriptor.id.as_str(),
                title: descriptor.title.as_str(),
                closable: descriptor.closable,
                role: descriptor.role,
                default_region: descriptor.default_region,
                default_floating: descriptor.default_floating,
            })
            .collect::<Vec<_>>();
        managed.sort_by(|a, b| a.title.cmp(b.title).then_with(|| a.id.cmp(b.id)));
        descriptors.extend(managed);
        descriptors
    }

    fn window_menu_entries(&self) -> Vec<WindowMenuEntry> {
        self.descriptors_for_menu()
            .into_iter()
            .map(|descriptor| WindowMenuEntry {
                id: SharedString::from(descriptor.id),
                title: SharedString::from(descriptor.title),
                open: self.tree.is_mounted(descriptor.id)
                    || self.floating.iter().any(|panel| panel == descriptor.id),
                closable: descriptor.closable,
            })
            .collect()
    }

    fn leaf_slot(&self, leaf: &LeafLayout) -> LeafSlot {
        let tabs: Vec<TabSlot> = leaf
            .tabs
            .iter()
            .enumerate()
            .map(|(index, panel)| TabSlot {
                panel_id: SharedString::from(panel.as_str()),
                title: SharedString::from(self.title_for(panel)),
                active: index == leaf.selected,
            })
            .collect();
        let selected_panel = leaf.tabs.get(leaf.selected).cloned().unwrap_or_default();
        LeafSlot {
            x: leaf.rect.x,
            y: leaf.rect.y,
            w: leaf.rect.w,
            h: leaf.rect.h,
            tabs: ModelRc::new(VecModel::from(tabs)),
            selected_panel: SharedString::from(selected_panel),
            empty: leaf.tabs.is_empty(),
        }
    }

    fn can_drop_panel_on_leaf(
        &self,
        panel: &str,
        target_path: &[usize],
        _position: DropPosition,
    ) -> bool {
        let Some(panel_role) = self.descriptor_for(panel).map(|descriptor| descriptor.role) else {
            return false;
        };
        let Some(DockNode::Leaf { tabs, .. }) = self.tree.node_at(target_path) else {
            return false;
        };
        tabs.iter().all(|tab| {
            tab == panel
                || self
                    .descriptor_for(tab)
                    .map(|descriptor| descriptor.role == panel_role)
                    .unwrap_or(false)
        })
    }

    fn splitter_min_fraction(
        &self,
        split_path: &[usize],
        gutter: usize,
        vertical: bool,
    ) -> Option<f32> {
        let DockNode::Split { children, .. } = self.tree.node_at(split_path)? else {
            return None;
        };
        if gutter + 1 >= children.len() {
            return None;
        }
        let left = node_min_extent(&children[gutter].node, vertical, self);
        let right = node_min_extent(&children[gutter + 1].node, vertical, self);
        let axis = self
            .layout
            .splitters
            .iter()
            .find(|sp| sp.split_path == split_path && sp.gutter == gutter)?
            .axis_available;
        Some((left.max(right) / axis).clamp(0.0, 0.49))
    }
}

/// Push `rows` into a persistent [`VecModel`] without ever swapping the model
/// handle: update each row in place when the length is unchanged (so bound
/// delegates survive — keyboard focus included), and only replace the inner
/// vector wholesale when the length differs. The `ModelRc` the bridge holds is
/// never recreated, so the inspector and dock surfaces keep focus across the
/// common same-length refresh.
pub(crate) fn replace_model_rows<T: Clone + 'static>(model: &VecModel<T>, rows: Vec<T>) {
    if model.row_count() == rows.len() {
        for (index, row) in rows.into_iter().enumerate() {
            model.set_row_data(index, row);
        }
    } else {
        model.set_vec(rows);
    }
}

/// Encode a [`DropPosition`] as the bridge's `panel-drag-hovered-zone` int:
/// 0 = Center, 1 = Left, 2 = Right, 3 = Top, 4 = Bottom. (-1, written by the
/// caller, means "no leaf hovered".) Kept beside the drag handlers so the encoding
/// stays in one place; the Slint overlay decodes the same scheme.
pub(crate) fn zone_to_int(position: DropPosition) -> i32 {
    match position {
        DropPosition::Center => 0,
        DropPosition::Edge(Side::Left) => 1,
        DropPosition::Edge(Side::Right) => 2,
        DropPosition::Edge(Side::Top) => 3,
        DropPosition::Edge(Side::Bottom) => 4,
    }
}

fn splitter_slot(sp: &SplitterLayout) -> SplitterSlot {
    SplitterSlot {
        x: sp.rect.x,
        y: sp.rect.y,
        w: sp.rect.w,
        h: sp.rect.h,
        vertical: sp.vertical,
    }
}

fn node_min_extent(node: &DockNode, vertical_splitter: bool, state: &DockState) -> f32 {
    match node {
        DockNode::Leaf { tabs, .. } => {
            let role = tabs
                .iter()
                .find_map(|tab| state.descriptor_for(tab).map(|descriptor| descriptor.role));
            match role {
                Some(role) if vertical_splitter => registry::role_min_width(role),
                Some(role) => registry::role_min_height(role),
                None => FALLBACK_MIN_LEAF_PX,
            }
        }
        DockNode::Split { children, .. } => children
            .iter()
            .map(|child| node_min_extent(&child.node, vertical_splitter, state))
            .fold(FALLBACK_MIN_LEAF_PX, f32::max),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dock::registry::{
        ASSETS, ASSET_PREVIEW, GAME_VIEW, INSPECTOR, LOG, PROFILER, TASKS, TIMELINE, VIEWPORT,
        WORLD_HIERARCHY,
    };
    use std::fs;
    use std::path::{Path, PathBuf};

    struct TempProject(PathBuf);

    impl TempProject {
        fn new(tag: &str) -> Self {
            let dir =
                std::env::temp_dir().join(format!("acacia-dock-bind-{}-{tag}", std::process::id()));
            let _ = fs::remove_dir_all(&dir);
            fs::create_dir_all(&dir).unwrap();
            Self(dir)
        }

        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for TempProject {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    /// Build a state solved over a known area, ready for index-resolution tests.
    fn solved(area: Size) -> DockState {
        let mut state = DockState::new();
        state.set_area(area.w, area.h);
        state.resolve();
        state
    }

    fn bottom_tool_leaf_index(state: &DockState) -> usize {
        state
            .layout
            .leaves
            .iter()
            .position(|leaf| {
                leaf.tabs.iter().any(|tab| tab == ASSETS)
                    && leaf.tabs.iter().any(|tab| tab == TIMELINE)
                    && leaf
                        .tabs
                        .iter()
                        .all(|tab| matches!(registry::role_for(tab), Some(PanelRole::Tool)))
            })
            .expect("bottom tool leaf present")
    }

    #[test]
    fn bind_project_restores_viewport_as_authoring_surface() {
        let project = TempProject::new("viewport-authoring");
        let mut saved_tree = registry::default_tree();
        assert!(saved_tree.select_panel(GAME_VIEW));
        assert!(saved_tree.is_selected(GAME_VIEW));
        persist::save(project.path(), &saved_tree, &[]).unwrap();

        let mut state = DockState::new();
        state.bind_project(project.path().to_path_buf());

        assert!(state.is_viewport_visible());
        assert!(!state.is_game_view_visible());
    }

    #[test]
    fn managed_panels_are_window_menu_entries_and_dock_like_registered_panels() {
        let mut state = solved(Size {
            w: 1280.0,
            h: 720.0,
        });
        state.set_managed_panels(vec![ManagedPanelDescriptor {
            id: "acacia.tests.plugin.window".to_string(),
            title: "Plugin Window".to_string(),
            closable: true,
            role: PanelRole::Inspector,
            default_region: Region::Right,
            default_floating: false,
        }]);

        let menu = state.window_menu_entries();
        let entry = menu
            .iter()
            .find(|entry| entry.id.as_str() == "acacia.tests.plugin.window")
            .expect("managed panel should appear in Window menu");
        assert_eq!(entry.title.as_str(), "Plugin Window");
        assert!(!entry.open);

        state.toggle_panel("acacia.tests.plugin.window");
        state.resolve();

        assert!(state.is_panel_mounted("acacia.tests.plugin.window"));
        let leaf = state
            .layout
            .leaves
            .iter()
            .find(|leaf| {
                leaf.tabs
                    .iter()
                    .any(|tab| tab == "acacia.tests.plugin.window")
            })
            .expect("managed panel should dock into a leaf");
        let slot = state.leaf_slot(leaf);
        let tab = (0..slot.tabs.row_count())
            .filter_map(|index| slot.tabs.row_data(index))
            .find(|tab| tab.panel_id.as_str() == "acacia.tests.plugin.window")
            .expect("managed panel tab should be present");
        assert_eq!(tab.title.as_str(), "Plugin Window");
    }

    #[test]
    fn disabled_package_panels_are_not_menu_entries_or_openable() {
        let packages = acacia_engine_packages::resolve_engine_packages(["acacia-render"]).unwrap();
        let mut state = DockState::new();
        state.set_panel_availability(registry::PanelAvailability::for_packages(&packages));
        state.set_area(1280.0, 720.0);
        state.resolve();

        let menu_ids = state
            .window_menu_entries()
            .into_iter()
            .map(|entry| entry.id.to_string())
            .collect::<Vec<_>>();
        assert!(menu_ids.contains(&VIEWPORT.to_string()));
        assert!(!menu_ids.contains(&TIMELINE.to_string()));

        state.toggle_panel(TIMELINE);
        state.open_or_select_panel(TIMELINE);
        state.float_panel(TIMELINE);

        assert!(!state.is_panel_mounted(TIMELINE));
    }

    #[test]
    fn managed_panels_can_default_to_floating_without_being_remapped() {
        let mut state = solved(Size {
            w: 1280.0,
            h: 720.0,
        });
        state.set_managed_panels(vec![ManagedPanelDescriptor {
            id: "acacia.tests.floating.window".to_string(),
            title: "Floating Plugin".to_string(),
            closable: true,
            role: PanelRole::Render,
            default_region: Region::Center,
            default_floating: true,
        }]);

        state.toggle_panel("acacia.tests.floating.window");

        assert!(state.is_floating("acacia.tests.floating.window"));
        assert!(state.is_panel_mounted("acacia.tests.floating.window"));
    }

    #[test]
    fn set_area_ignores_zero_size_startup_callbacks() {
        let mut state = solved(Size {
            w: 1280.0,
            h: 700.0,
        });
        let before = state.area;

        state.set_area(0.0, 0.0);

        assert_eq!(state.area, before);
    }

    #[test]
    fn select_tab_resolves_leaf_index_to_the_right_leaf() {
        let mut state = solved(Size {
            w: 1280.0,
            h: 720.0,
        });
        // Find the solve-order index of the bottom leaf.
        let leaf_index = bottom_tool_leaf_index(&state);
        state.select_tab(leaf_index, 1);
        let path = state.layout.leaves[leaf_index].path.clone();
        match state.tree.node_at(&path) {
            Some(crate::dock::model::DockNode::Leaf { selected, .. }) => assert_eq!(*selected, 1),
            other => panic!("unexpected node: {other:?}"),
        }
    }

    #[test]
    fn drag_splitter_resolves_index_and_moves_the_boundary() {
        let mut state = solved(Size {
            w: 1280.0,
            h: 700.0,
        });
        // The first vertical gutter sits between the authoring hierarchy leaf
        // and the center column.
        let sp_index = state
            .layout
            .splitters
            .iter()
            .position(|s| s.vertical)
            .expect("a vertical gutter exists");
        let sp = state.layout.splitters[sp_index].clone();
        // Drag the boundary to 40% of the root split's extent.
        let cursor = sp.axis_origin + 0.40 * sp.axis_available;
        state.drag_splitter(sp_index, cursor);
        state.resolve();
        let hierarchy_leaf = state
            .layout
            .leaves
            .iter()
            .find(|l| l.tabs.iter().any(|tab| tab == WORLD_HIERARCHY))
            .unwrap();
        // The hierarchy leaf should now occupy roughly 40% of the usable width.
        let ratio = hierarchy_leaf.rect.w / sp.axis_available;
        assert!(
            (ratio - 0.40).abs() < 0.02,
            "hierarchy width ratio was {ratio}"
        );
    }

    #[test]
    fn drag_splitter_clamps_bottom_tool_stack_to_role_minimum() {
        let mut state = solved(Size {
            w: 1280.0,
            h: 720.0,
        });
        let sp_index = state
            .layout
            .splitters
            .iter()
            .position(|s| !s.vertical)
            .expect("a horizontal gutter exists");
        let sp = state.layout.splitters[sp_index].clone();
        let cursor = sp.axis_origin + 0.98 * sp.axis_available;
        state.drag_splitter(sp_index, cursor);
        state.resolve();

        let tool_leaf = state
            .layout
            .leaves
            .iter()
            .find(|leaf| leaf.tabs.iter().any(|tab| tab == TIMELINE))
            .expect("timeline remains in the tool stack");
        assert!(
            tool_leaf.rect.h + 0.5 >= registry::role_min_height(PanelRole::Tool),
            "tool stack height {} fell below role minimum",
            tool_leaf.rect.h
        );
    }

    #[test]
    fn drop_panel_center_ignores_cross_role_target_leaf() {
        let mut state = solved(Size {
            w: 1280.0,
            h: 720.0,
        });
        let before = state.tree.clone();
        let target = bottom_tool_leaf_index(&state);
        state.drop_panel(target, WORLD_HIERARCHY, 0.5, 0.5);
        assert_eq!(state.tree, before);
    }

    #[test]
    fn drop_panel_center_allows_same_role_target_leaf() {
        let mut state = solved(Size {
            w: 1280.0,
            h: 720.0,
        });
        let target = bottom_tool_leaf_index(&state);
        state.drop_panel(target, TASKS, 0.5, 0.5);
        let (path, selected) = state.tree.find_panel(TASKS).unwrap();
        match state.tree.node_at(&path) {
            Some(crate::dock::model::DockNode::Leaf { tabs, .. }) => {
                assert!(tabs
                    .iter()
                    .all(|tab| { matches!(registry::role_for(tab), Some(PanelRole::Tool)) }));
                assert_eq!(selected, tabs.len() - 1);
            }
            other => panic!("unexpected node: {other:?}"),
        }
    }

    #[test]
    fn drop_panel_edge_ignores_cross_role_target_leaf() {
        let mut state = solved(Size {
            w: 1280.0,
            h: 720.0,
        });
        let before = state.tree.clone();
        let target = state
            .layout
            .leaves
            .iter()
            .position(|l| l.tabs == [VIEWPORT, ASSET_PREVIEW, GAME_VIEW])
            .unwrap();
        state.drop_panel(target, INSPECTOR, 0.05, 0.5);
        assert_eq!(state.tree, before);
    }

    // --- Panel-tab drag docking ---

    #[test]
    fn leaf_at_maps_a_pixel_to_its_leaf_and_none_outside() {
        let state = solved(Size {
            w: 1280.0,
            h: 720.0,
        });
        // Every leaf's own center must hit-test back to itself.
        for (index, leaf) in state.layout.leaves.iter().enumerate() {
            let cx = leaf.rect.x + leaf.rect.w / 2.0;
            let cy = leaf.rect.y + leaf.rect.h / 2.0;
            assert_eq!(
                state.leaf_at(cx, cy),
                Some(index),
                "a leaf's center should hit-test to itself"
            );
        }
        // Far outside the dock area hits nothing.
        assert_eq!(state.leaf_at(-50.0, -50.0), None);
        assert_eq!(state.leaf_at(5000.0, 5000.0), None);
    }

    #[test]
    fn leaf_at_returns_none_in_a_splitter_gutter() {
        let state = solved(Size {
            w: 1280.0,
            h: 720.0,
        });
        // The center of a vertical gutter sits between two leaves; the solved leaf
        // rects exclude the gutter, so the point belongs to no leaf.
        let gutter = state
            .layout
            .splitters
            .iter()
            .find(|s| s.vertical)
            .expect("a vertical gutter exists");
        let gx = gutter.rect.x + gutter.rect.w / 2.0;
        let gy = gutter.rect.y + gutter.rect.h / 2.0;
        assert_eq!(
            state.leaf_at(gx, gy),
            None,
            "a point inside the gutter belongs to no leaf"
        );
    }

    #[test]
    fn hover_zone_is_non_mutating_and_agrees_with_drop_zone() {
        let state = solved(Size {
            w: 1280.0,
            h: 720.0,
        });
        let tree_before = state.tree.clone();
        let leaf_index = 0;
        let r = state.layout.leaves[leaf_index].rect.clone();
        // Body center -> Center.
        let bx = r.x + r.w / 2.0;
        let by = r.y + TAB_STRIP_PX + (r.h - TAB_STRIP_PX) / 2.0;
        assert_eq!(
            state.hover_zone(leaf_index, bx, by),
            Some(crate::dock::model::DropPosition::Center)
        );
        // Far-left of the body -> Left edge.
        let lx = r.x + 0.02 * r.w;
        assert_eq!(
            state.hover_zone(leaf_index, lx, by),
            Some(crate::dock::model::DropPosition::Edge(
                crate::dock::model::Side::Left
            ))
        );
        // Top of the body -> Top edge.
        let ty = r.y + TAB_STRIP_PX + 0.02 * (r.h - TAB_STRIP_PX);
        assert_eq!(
            state.hover_zone(leaf_index, bx, ty),
            Some(crate::dock::model::DropPosition::Edge(
                crate::dock::model::Side::Top
            ))
        );
        // hover_zone never touched the tree.
        assert_eq!(
            state.tree, tree_before,
            "hover_zone must not mutate the tree"
        );
    }

    #[test]
    fn hover_zone_for_panel_hides_incompatible_role_targets() {
        let state = solved(Size {
            w: 1280.0,
            h: 720.0,
        });
        let inspector_leaf = state
            .layout
            .leaves
            .iter()
            .position(|leaf| leaf.tabs == [INSPECTOR])
            .expect("inspector leaf exists");
        let rect = state.layout.leaves[inspector_leaf].rect;
        let x = rect.x + rect.w / 2.0;
        let y = rect.y + TAB_STRIP_PX + (rect.h - TAB_STRIP_PX) / 2.0;
        assert_eq!(
            state.hover_zone_for_panel(inspector_leaf, TIMELINE, x, y),
            None,
            "Timeline must not preview a tab/drop target on the Inspector leaf"
        );
    }

    #[test]
    fn hover_zone_matches_drop_panel_for_the_same_cursor() {
        // The zone hover_zone reports for a cursor must be the same one drop_panel
        // would apply: pick an edge point, classify it, drop there, and confirm the
        // tree split matches what drop_panel_zone produced.
        let mut a = solved(Size {
            w: 1280.0,
            h: 720.0,
        });
        let mut b = solved(Size {
            w: 1280.0,
            h: 720.0,
        });
        let target = a
            .layout
            .leaves
            .iter()
            .position(|l| l.tabs == [VIEWPORT, ASSET_PREVIEW, GAME_VIEW])
            .unwrap();
        let r = a.layout.leaves[target].rect.clone();
        // A left-edge cursor in the body.
        let cx = r.x + 0.05 * r.w;
        let cy = r.y + TAB_STRIP_PX + (r.h - TAB_STRIP_PX) / 2.0;
        let zone = a.hover_zone(target, cx, cy).expect("a zone");
        a.drop_panel_zone(target, GAME_VIEW, zone);
        // drop_panel takes normalized BODY coords; the same cursor normalized.
        let nx = (cx - r.x) / r.w;
        let ny = (cy - (r.y + TAB_STRIP_PX)) / (r.h - TAB_STRIP_PX);
        b.drop_panel(target, GAME_VIEW, nx, ny);
        assert_eq!(
            a.tree, b.tree,
            "drop_panel_zone(hover_zone(cursor)) must match drop_panel(normalized cursor)"
        );
    }

    #[test]
    fn zone_int_encoding_round_trips_every_variant() {
        use crate::dock::model::{DropPosition, Side};
        assert_eq!(zone_to_int(DropPosition::Center), 0);
        assert_eq!(zone_to_int(DropPosition::Edge(Side::Left)), 1);
        assert_eq!(zone_to_int(DropPosition::Edge(Side::Right)), 2);
        assert_eq!(zone_to_int(DropPosition::Edge(Side::Top)), 3);
        assert_eq!(zone_to_int(DropPosition::Edge(Side::Bottom)), 4);
    }

    #[test]
    fn drop_panel_zone_center_ignores_cross_role_target() {
        let mut state = solved(Size {
            w: 1280.0,
            h: 720.0,
        });
        let before = state.tree.clone();
        let target = bottom_tool_leaf_index(&state);
        state.drop_panel_zone(
            target,
            WORLD_HIERARCHY,
            crate::dock::model::DropPosition::Center,
        );
        assert_eq!(state.tree, before);
    }

    #[test]
    fn drop_panel_zone_edge_ignores_cross_role_target() {
        let mut state = solved(Size {
            w: 1280.0,
            h: 720.0,
        });
        let before = state.tree.clone();
        let target = state
            .layout
            .leaves
            .iter()
            .position(|l| l.tabs == [VIEWPORT, ASSET_PREVIEW, GAME_VIEW])
            .unwrap();
        state.drop_panel_zone(
            target,
            INSPECTOR,
            crate::dock::model::DropPosition::Edge(crate::dock::model::Side::Left),
        );
        assert_eq!(state.tree, before);
    }

    #[test]
    fn drag_drop_outside_every_leaf_floats_the_panel() {
        // A release whose dock-area point lies in no leaf (here, far outside the
        // solved area) resolves to no target, so the dropped handler floats the
        // panel. This test exercises the state transition the handler performs.
        let mut state = solved(Size {
            w: 1280.0,
            h: 720.0,
        });
        // window_to_area with a zero origin is identity; a point past the area hits
        // no leaf.
        let (ax, ay) = state.window_to_area(5000.0, 5000.0);
        assert_eq!(state.leaf_at(ax, ay), None, "released outside every leaf");
        // The handler's outside branch floats the panel.
        assert!(state.float_panel(INSPECTOR));
        assert!(state.is_floating(INSPECTOR));
        assert!(!state.tree.is_mounted(INSPECTOR));
    }

    #[test]
    fn window_to_area_subtracts_the_recorded_origin() {
        let mut state = solved(Size {
            w: 1280.0,
            h: 720.0,
        });
        state.set_area_origin(10.0, 30.0);
        assert_eq!(state.window_to_area(110.0, 130.0), (100.0, 100.0));
        assert_eq!(state.area_origin(), (10.0, 30.0));
    }

    #[test]
    fn viewport_mounted_reflects_the_tree() {
        let mut state = DockState::new();
        assert!(state.is_viewport_mounted());
        assert!(
            state.is_viewport_visible()
                || state.is_asset_preview_visible()
                || state.is_game_view_visible()
        );
        state.tree.close_panel(VIEWPORT);
        state.tree.close_panel(ASSET_PREVIEW);
        state.tree.close_panel(GAME_VIEW);
        assert!(!state.is_viewport_mounted());
        assert!(!state.is_viewport_visible());
        assert!(!state.is_asset_preview_visible());
        assert!(!state.is_game_view_visible());
        // Inspector is unaffected.
        assert!(state.tree.is_mounted(INSPECTOR));
    }

    #[test]
    fn profiler_visible_requires_selected_tab_or_floating_window() {
        let mut state = DockState::new();
        assert!(state.is_profiler_mounted());
        assert!(!state.is_profiler_visible());

        let (path, tab) = state.tree.find_panel(PROFILER).unwrap();
        state.tree.select_tab(&path, tab);

        assert!(state.is_profiler_visible());

        state.tree.close_panel(PROFILER);
        state.floating.push(PROFILER.into());

        assert!(state.is_profiler_mounted());
        assert!(state.is_profiler_visible());
    }

    #[test]
    fn toggle_panel_closes_then_reopens_a_closable_panel() {
        let mut state = DockState::new();
        assert!(state.tree.is_mounted(INSPECTOR));
        state.toggle_panel(INSPECTOR);
        assert!(!state.tree.is_mounted(INSPECTOR), "toggle should close it");
        state.toggle_panel(INSPECTOR);
        assert!(state.tree.is_mounted(INSPECTOR), "toggle should reopen it");
        // Reopened exactly once.
        let count = state
            .tree
            .mounted_panels()
            .iter()
            .filter(|p| *p == INSPECTOR)
            .count();
        assert_eq!(count, 1);
    }

    #[test]
    fn toggle_panel_refuses_to_close_the_non_closable_viewport() {
        let mut state = DockState::new();
        state.toggle_panel(VIEWPORT);
        assert!(state.is_viewport_mounted(), "viewport must stay mounted");
    }

    #[test]
    fn window_menu_entries_expose_open_state_and_closability() {
        let mut state = DockState::new();
        state.toggle_panel(INSPECTOR);

        let menu = state.window_menu_entries();
        let viewport = menu.iter().find(|entry| entry.id == VIEWPORT).unwrap();
        assert!(viewport.open);
        assert!(!viewport.closable);

        let inspector = menu.iter().find(|entry| entry.id == INSPECTOR).unwrap();
        assert!(!inspector.open);
        assert!(inspector.closable);
    }

    #[test]
    fn float_panel_detaches_from_tree_and_keeps_menu_open() {
        let mut state = DockState::new();
        assert!(state.tree.is_mounted(INSPECTOR));

        assert!(state.float_panel(INSPECTOR));

        assert!(!state.tree.is_mounted(INSPECTOR));
        assert!(state.is_floating(INSPECTOR));
        let menu = state.window_menu_entries();
        let inspector = menu.iter().find(|entry| entry.id == INSPECTOR).unwrap();
        assert!(inspector.open);
    }

    #[test]
    fn dock_floating_panel_returns_panel_to_home_region() {
        let mut state = DockState::new();
        state.float_panel(ASSETS);

        assert!(state.dock_floating_panel(ASSETS));

        assert!(!state.is_floating(ASSETS));
        assert!(state.tree.is_mounted(ASSETS));
        let (assets_path, _) = state.tree.find_panel(ASSETS).expect("assets remounted");
        match state.tree.node_at(&assets_path) {
            Some(crate::dock::model::DockNode::Leaf { tabs, .. }) => {
                assert!(
                    tabs.iter().any(|tab| tab == LOG),
                    "assets should return to the bottom-region tab stack"
                );
            }
            other => panic!("unexpected node: {other:?}"),
        }
    }

    #[test]
    fn bind_project_persists_and_restores_across_sessions() {
        let dir = std::env::temp_dir().join(format!("acacia-dock-bind-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // Session 1: close Inspector and persist.
        let mut first = DockState::new();
        first.bind_project(dir.clone());
        first.toggle_panel(INSPECTOR);
        first.save();
        assert!(!first.tree.is_mounted(INSPECTOR));

        // Session 2: a fresh state binding the same project restores the complete
        // v1 panel set.
        let mut second = DockState::new();
        second.bind_project(dir.clone());
        assert!(
            second.tree.is_mounted(INSPECTOR),
            "registered v1 panels are ensured on load"
        );
        assert!(second.is_viewport_mounted(), "views are ensured on load");

        // Reset returns to the factory layout (Inspector back).
        second.reset();
        assert!(second.tree.is_mounted(INSPECTOR));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn bind_project_restores_a_floating_panel_as_floating_not_docked() {
        let dir =
            std::env::temp_dir().join(format!("acacia-dock-float-restore-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();

        // Session 1: float Inspector out into its own window, then persist.
        let mut first = DockState::new();
        first.bind_project(dir.clone());
        assert!(first.float_panel(INSPECTOR));
        assert!(!first.tree.is_mounted(INSPECTOR));
        first.save();

        // Session 2: a fresh state binding the same project must restore Inspector
        // as FLOATING (so the caller recreates its window), never re-docked into
        // the tree — re-docking is what produced the windowless ghost.
        let mut second = DockState::new();
        second.bind_project(dir.clone());
        assert!(
            second.is_floating(INSPECTOR),
            "a panel saved floating restores as floating"
        );
        assert!(
            !second.tree.is_mounted(INSPECTOR),
            "a restored float must not also be docked"
        );
        assert_eq!(
            second.floating_panels(),
            vec![INSPECTOR.to_string()],
            "floating_panels reports the exact set of windows to recreate"
        );
        // The Window menu shows it open (open == docked || floating), and because
        // it is floating the startup path will recreate its window — no ghost.
        let menu = second.window_menu_entries();
        let inspector = menu.iter().find(|entry| entry.id == INSPECTOR).unwrap();
        assert!(
            inspector.open,
            "a restored float shows open in the Window menu"
        );

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn reopened_panel_lands_near_its_home_region() {
        let mut state = DockState::new();
        // Close then reopen Assets; it should rejoin a Bottom-region leaf (the one
        // still holding Log, also a Bottom panel).
        state.toggle_panel(ASSETS);
        state.toggle_panel(ASSETS);
        let (assets_path, _) = state.tree.find_panel(ASSETS).expect("assets remounted");
        match state.tree.node_at(&assets_path) {
            Some(crate::dock::model::DockNode::Leaf { tabs, .. }) => {
                assert!(tabs.iter().any(|t| t == LOG), "should rejoin the log leaf");
            }
            other => panic!("unexpected node: {other:?}"),
        }
    }

    #[test]
    fn dock_floating_inspector_restores_right_region() {
        let mut state = DockState::new();
        state.float_panel(INSPECTOR);

        assert!(state.dock_floating_panel(INSPECTOR));

        assert!(!state.is_floating(INSPECTOR));
        assert_eq!(state.tree.find_panel(INSPECTOR), Some((vec![2], 0)));
    }
}
