use crate::panels::{ASSET_PREVIEW, ASSETS, GAME_VIEW, PanelRole, VIEWPORT, WORLD_HIERARCHY};

use super::DockState;
use crate::dock::model::{DockNode, DropPosition, Side, drop_zone};
use crate::dock::registry::Region;

impl DockState {
    pub fn select_panel(&mut self, panel: &str) -> bool {
        self.tree.select_panel(panel)
    }

    /// The panel shown in the leaf that holds `panel`, when that is another
    /// panel. A floating or closed `panel` has no leaf to look in.
    pub fn selected_beside(&self, panel: &str) -> Option<String> {
        let (path, _) = self.tree.find_panel(panel)?;
        match self.tree.node_at(&path)? {
            DockNode::Leaf { tabs, selected } => tabs
                .get(*selected)
                .filter(|tab| tab.as_str() != panel)
                .cloned(),
            DockNode::Split { .. } => None,
        }
    }

    /// Select `panel` in place of `shown`, only while `shown` is the selected
    /// tab of the leaf that holds them both.
    pub fn select_panel_in_place_of(&mut self, panel: &str, shown: &str) -> bool {
        let (Some((path, index)), Some((shown_path, _))) =
            (self.tree.find_panel(panel), self.tree.find_panel(shown))
        else {
            return false;
        };
        if path != shown_path || !self.tree.is_selected(shown) {
            return false;
        }
        self.tree.select_tab(&path, index);
        true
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
        // Remember the tab's home so a later redock can restore it exactly
        // (finding E26) instead of always landing via the generic same-role
        // heuristic used when a closed panel is reopened from scratch.
        //
        // Only do this when `panel` is not its leaf's sole tab. Detaching a
        // solo tab empties the leaf, and the `normalize()` below removes that
        // empty leaf and compacts its surviving siblings' indices in the
        // parent `Split` -- a path recorded here (pre-normalize) can then
        // resolve to a DIFFERENT, still-valid leaf, and `dock_floating_panel`
        // would splice the tab into it instead of noticing anything is wrong.
        // When there is more than one tab the leaf survives normalization
        // untouched, so the recorded path stays valid.
        if let Some((path, tab_index)) = self.tree.find_panel(panel) {
            let leaf_survives = matches!(
                self.tree.node_at(&path),
                Some(DockNode::Leaf { tabs, .. }) if tabs.len() > 1
            );
            if leaf_survives {
                self.floating_origin
                    .insert(panel.to_string(), (path, tab_index));
            }
        }
        self.tree.detach_panel(panel);
        self.tree.normalize();
        self.floating.push(panel.to_string());
        true
    }

    /// Closing a native window restores a dockable panel to its previous home.
    /// Window-only extensions close instead of reopening the same native window.
    pub fn close_floating_window(&mut self, panel: &str) {
        if !self.is_floating(panel) {
            return;
        }
        if self
            .descriptor_for(panel)
            .is_some_and(|descriptor| descriptor.default_floating)
        {
            self.toggle_panel(panel);
        } else {
            self.dock_floating_panel(panel);
        }
    }

    pub fn dock_floating_panel(&mut self, panel: &str) -> bool {
        if !self.is_floating(panel) {
            return false;
        }
        self.floating.retain(|floating| floating != panel);
        // Restore the exact leaf + tab index recorded by `float_panel`, when that
        // leaf still exists; the leaf can vanish while floated (its last other
        // tab closed, or the region reshaped), so this falls back to the normal
        // near-home-region heuristic rather than silently doing nothing.
        let restored = self
            .floating_origin
            .remove(panel)
            .is_some_and(|(path, tab_index)| {
                self.tree.move_panel_to_index(panel, &path, tab_index)
            });
        if !restored {
            self.open_panel(panel);
        }
        true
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
            let position = drop_zone(nx, ny);
            if !self.can_drop_panel_on_leaf(panel, &path, position) {
                return;
            }
            self.tree.move_panel(panel, &path, position);
        }
    }

    /// Drop a panel onto the leaf at solve-order `leaf_index` at an already-resolved
    /// [`DropPosition`]. The hand-rolled drag computes the zone live (via
    /// [`Self::hover_zone_for_panel`]) for its preview, so the dropped handler reuses it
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

    pub(super) fn select_default_panel(&mut self) {
        for panel in [VIEWPORT, ASSET_PREVIEW, GAME_VIEW, ASSETS, WORLD_HIERARCHY] {
            if self.tree.select_panel(panel) {
                return;
            }
        }
    }

    pub(super) fn can_drop_panel_on_leaf(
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
            Region::Left => self.tree.insert_panel_at_root_edge(panel, Side::Left, 0.18),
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
}
