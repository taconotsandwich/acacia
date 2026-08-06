use std::rc::Rc;

use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

use super::DockState;
use crate::dock::projection::{replace_model_rows, splitter_slot};
use crate::dock::registry;
use crate::dock::solve::{self, LeafLayout};
use crate::{EditorBridge, LeafSlot, MainWindow, SplitterSlot, TabSlot};

impl DockState {
    /// Re-solve against the current area, caching the result for index
    /// resolution.
    pub(super) fn resolve(&mut self) {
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

        replace_model_rows(&self.window_menu_model, self.window_menu_entries());
        bridge.set_window_menu(ModelRc::from(Rc::clone(&self.window_menu_model)));
    }

    pub(super) fn leaf_slot(&self, leaf: &LeafLayout) -> LeafSlot {
        let tabs: Vec<TabSlot> = leaf
            .tabs
            .iter()
            .enumerate()
            .map(|(index, panel)| TabSlot {
                panel_id: SharedString::from(panel.as_str()),
                title: SharedString::from(self.title_for(panel)),
                short_title: SharedString::from(self.short_title_for(panel)),
                active: index == leaf.selected,
            })
            .collect();
        let selected_panel = leaf.tabs.get(leaf.selected).cloned().unwrap_or_default();
        let selected_panel_known = registry::is_registered_panel(&selected_panel);
        LeafSlot {
            x: leaf.rect.x,
            y: leaf.rect.y,
            w: leaf.rect.w,
            h: leaf.rect.h,
            tabs: ModelRc::new(VecModel::from(tabs)),
            selected_panel: SharedString::from(selected_panel),
            selected_panel_known,
            empty: leaf.tabs.is_empty(),
        }
    }
}
