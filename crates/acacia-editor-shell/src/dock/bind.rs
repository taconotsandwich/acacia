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
use super::registry::{self, Region};
use super::solve::{self, Layout, LeafLayout, Size, SplitterLayout};
use crate::{EditorBridge, LeafSlot, MainWindow, SplitterSlot, TabSlot, WindowMenuEntry};

/// Minimum leaf extent (px) along a split axis, enforced during splitter drags.
const MIN_LEAF_PX: f32 = 80.0;

/// Live dock layout state. Kept in its own `RefCell` (separate from the editor
/// host) so a dock mutation never transitively needs the host borrow.
pub struct DockState {
    tree: DockTree,
    floating: Vec<String>,
    area: Size,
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
            area: Size { w: 0.0, h: 0.0 },
            layout: Layout::default(),
            layout_root: None,
            leaf_model: Rc::new(VecModel::default()),
            splitter_model: Rc::new(VecModel::default()),
            window_menu_model: Rc::new(VecModel::default()),
        }
    }

    /// Point persistence at a project root and restore any saved layout. Falls
    /// back to the default tree when there is no valid saved layout. Always
    /// ensures every registered v1 panel is present.
    pub fn bind_project(&mut self, project_root: PathBuf) {
        if let Some(tree) = persist::load(&project_root) {
            self.tree = tree;
            self.ensure_registered_panels();
        }
        self.layout_root = Some(project_root);
    }

    /// Persist the current layout, if bound to a project. Best-effort: an I/O
    /// failure is logged but never blocks editing.
    pub fn save(&self) {
        if let Some(root) = &self.layout_root {
            if let Err(err) = persist::save(root, &self.tree) {
                eprintln!("acacia-editor-shell: failed to save dock layout: {err}");
                // Surface the persistence failure in the editor console too. This
                // call site has no window/host handle, so route through `tracing`,
                // which the ConsoleTracingLayer drains into the console panel.
                tracing::error!("failed to save dock layout: {err}");
            }
        }
    }

    /// Reset to the factory layout (the Reset Layout menu action).
    pub fn reset(&mut self) {
        self.tree = registry::default_tree();
    }

    /// Open any registered panel that is not currently mounted, so a stale or
    /// hand-edited layout cannot hide v1 editor surfaces.
    fn ensure_registered_panels(&mut self) {
        for descriptor in registry::descriptors() {
            if !self.tree.is_mounted(descriptor.id) && !self.is_floating(descriptor.id) {
                self.open_panel(descriptor.id);
            }
        }
    }

    /// Record a new dock-area size (re-solved on the next push).
    pub fn set_area(&mut self, w: f32, h: f32) {
        if w < 1.0 || h < 1.0 {
            return;
        }
        self.area = Size { w, h };
    }

    /// Whether the viewport panel is currently docked (gates the readback timer).
    pub fn is_viewport_mounted(&self) -> bool {
        self.tree.is_mounted(registry::VIEWPORT)
            || self.tree.is_mounted(registry::PLAY_VIEW)
            || self.is_floating(registry::VIEWPORT)
            || self.is_floating(registry::PLAY_VIEW)
    }

    pub fn is_world_view_visible(&self) -> bool {
        self.tree.is_selected(registry::VIEWPORT) || self.is_floating(registry::VIEWPORT)
    }

    pub fn is_play_view_visible(&self) -> bool {
        self.tree.is_selected(registry::PLAY_VIEW) || self.is_floating(registry::PLAY_VIEW)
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
            let min_fraction = (MIN_LEAF_PX / sp.axis_available).clamp(0.0, 0.49);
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
            let closable = registry::descriptor(panel)
                .map(|d| d.closable)
                .unwrap_or(true);
            if closable {
                self.tree.close_panel(panel);
            }
        } else if registry::is_known(panel) {
            self.open_panel(panel);
        }
    }

    pub fn float_panel(&mut self, panel: &str) -> bool {
        if !registry::is_known(panel) || self.is_floating(panel) {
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
        let Some(descriptor) = registry::descriptor(panel) else {
            return;
        };

        if let Some(target) = self.pick_same_region_target(descriptor.default_region) {
            self.tree.move_panel(panel, &target, DropPosition::Center);
            return;
        }

        match descriptor.default_region {
            Region::Left => self.tree.insert_panel_at_root_edge(panel, Side::Left, 0.20),
            Region::Right => self
                .tree
                .insert_panel_at_root_edge(panel, Side::Right, 0.24),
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

    /// Choose a leaf already holding a panel of the same home region.
    fn pick_same_region_target(&self, region: Region) -> Option<Vec<usize>> {
        let paths = self.tree.leaf_paths();
        for path in &paths {
            if let Some(DockNode::Leaf { tabs, .. }) = self.tree.node_at(path) {
                let same_region = tabs.iter().any(|tab| {
                    registry::descriptor(tab)
                        .map(|d| d.default_region == region)
                        .unwrap_or(false)
                });
                if same_region {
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
        if !registry::is_known(panel) || self.is_floating(panel) {
            return;
        }
        if let Some(leaf) = self.layout.leaves.get(leaf_index) {
            let path = leaf.path.clone();
            let position = super::model::drop_zone(nx, ny);
            self.tree.move_panel(panel, &path, position);
        }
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
        let leaves: Vec<LeafSlot> = self.layout.leaves.iter().map(leaf_slot).collect();
        let splitters: Vec<SplitterSlot> =
            self.layout.splitters.iter().map(splitter_slot).collect();
        replace_model_rows(&self.leaf_model, leaves);
        replace_model_rows(&self.splitter_model, splitters);
        bridge.set_dock_leaves(ModelRc::from(Rc::clone(&self.leaf_model)));
        bridge.set_dock_splitters(ModelRc::from(Rc::clone(&self.splitter_model)));

        // Refresh the Window menu's open-state alongside the layout.
        replace_model_rows(
            &self.window_menu_model,
            window_menu_entries(&self.tree, &self.floating),
        );
        bridge.set_window_menu(ModelRc::from(Rc::clone(&self.window_menu_model)));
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

fn window_menu_entries(tree: &DockTree, floating: &[String]) -> Vec<WindowMenuEntry> {
    registry::descriptors()
        .iter()
        .map(|descriptor| WindowMenuEntry {
            id: SharedString::from(descriptor.id),
            title: SharedString::from(descriptor.title),
            open: tree.is_mounted(descriptor.id)
                || floating.iter().any(|panel| panel == descriptor.id),
            closable: descriptor.closable,
        })
        .collect()
}

fn leaf_slot(leaf: &LeafLayout) -> LeafSlot {
    let tabs: Vec<TabSlot> = leaf
        .tabs
        .iter()
        .enumerate()
        .map(|(index, panel)| TabSlot {
            panel_id: SharedString::from(panel.as_str()),
            title: SharedString::from(registry::title_for(panel)),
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

fn splitter_slot(sp: &SplitterLayout) -> SplitterSlot {
    SplitterSlot {
        x: sp.rect.x,
        y: sp.rect.y,
        w: sp.rect.w,
        h: sp.rect.h,
        vertical: sp.vertical,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dock::registry::{
        ASSETS, CONSOLE, HIERARCHY, INSPECTOR, PLAY_VIEW, PROFILER, TASKS, VIEWPORT,
    };

    /// Build a state solved over a known area, ready for index-resolution tests.
    fn solved(area: Size) -> DockState {
        let mut state = DockState::new();
        state.set_area(area.w, area.h);
        state.resolve();
        state
    }

    #[test]
    fn set_area_ignores_zero_size_startup_callbacks() {
        let mut state = solved(Size {
            w: 1000.0,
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
        let leaf_index = state
            .layout
            .leaves
            .iter()
            .position(|l| l.tabs == [ASSETS, CONSOLE, PROFILER, TASKS])
            .expect("bottom leaf present");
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
            w: 1000.0,
            h: 700.0,
        });
        // The first vertical gutter sits between Hierarchy and the center column.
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
        let hierarchy = state
            .layout
            .leaves
            .iter()
            .find(|l| l.tabs == [HIERARCHY])
            .unwrap();
        // Hierarchy should now occupy roughly 40% of the usable width.
        let ratio = hierarchy.rect.w / sp.axis_available;
        assert!(
            (ratio - 0.40).abs() < 0.02,
            "hierarchy width ratio was {ratio}"
        );
    }

    #[test]
    fn drop_panel_center_adds_a_tab_to_the_target_leaf() {
        let mut state = solved(Size {
            w: 1280.0,
            h: 720.0,
        });
        let target = state
            .layout
            .leaves
            .iter()
            .position(|l| l.tabs == [ASSETS, CONSOLE, PROFILER, TASKS])
            .unwrap();
        // Drop World Nodes into the center of the bottom leaf.
        state.drop_panel(target, HIERARCHY, 0.5, 0.5);
        let (path, _) = state.tree.find_panel(HIERARCHY).unwrap();
        match state.tree.node_at(&path) {
            Some(crate::dock::model::DockNode::Leaf { tabs, .. }) => {
                assert!(tabs.iter().any(|t| t == CONSOLE), "joined the bottom leaf");
                assert!(tabs.iter().any(|t| t == HIERARCHY));
            }
            other => panic!("unexpected node: {other:?}"),
        }
    }

    #[test]
    fn drop_panel_edge_splits_the_target_leaf() {
        let mut state = solved(Size {
            w: 1280.0,
            h: 720.0,
        });
        let before_leaves = state.layout.leaves.len();
        let target = state
            .layout
            .leaves
            .iter()
            .position(|l| l.tabs == [VIEWPORT, PLAY_VIEW])
            .unwrap();
        // Drop Inspector on the left edge of the viewport leaf -> a new split.
        state.drop_panel(target, INSPECTOR, 0.05, 0.5);
        state.resolve();
        assert!(
            state.layout.leaves.len() >= before_leaves,
            "an edge drop should not reduce the leaf count"
        );
        // Inspector and viewport now share a horizontal split (inspector left).
        let (ins, _) = state.tree.find_panel(INSPECTOR).unwrap();
        let (vp, _) = state.tree.find_panel(VIEWPORT).unwrap();
        assert_eq!(ins.len(), vp.len(), "siblings sit at the same depth");
        assert_ne!(ins, vp);
    }

    #[test]
    fn viewport_mounted_reflects_the_tree() {
        let mut state = DockState::new();
        assert!(state.is_viewport_mounted());
        assert!(state.is_world_view_visible() || state.is_play_view_visible());
        state.tree.close_panel(VIEWPORT);
        state.tree.close_panel(PLAY_VIEW);
        assert!(!state.is_viewport_mounted());
        assert!(!state.is_world_view_visible());
        assert!(!state.is_play_view_visible());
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

        let menu = window_menu_entries(&state.tree, &state.floating);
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
        let menu = window_menu_entries(&state.tree, &state.floating);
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
                    tabs.iter().any(|tab| tab == CONSOLE),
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
    fn reopened_panel_lands_near_its_home_region() {
        let mut state = DockState::new();
        // Close then reopen Assets; it should rejoin a Bottom-region leaf (the one
        // still holding Log, also a Bottom panel).
        state.toggle_panel(ASSETS);
        state.toggle_panel(ASSETS);
        let (assets_path, _) = state.tree.find_panel(ASSETS).expect("assets remounted");
        match state.tree.node_at(&assets_path) {
            Some(crate::dock::model::DockNode::Leaf { tabs, .. }) => {
                assert!(
                    tabs.iter().any(|t| t == CONSOLE),
                    "should rejoin the console leaf"
                );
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
