use super::projection::{persistent_model, splitter_slot};
use crate::{EditorBridge, LeafSlot, MainWindow, SplitterSlot, TabSlot};
use acacia_editor::dock::controller::{DockLeaf, DockState, WindowMenuEntry};
use slint::{ComponentHandle, ModelRc, VecModel};

pub fn push_models(state: &mut DockState, window: &MainWindow) {
    state.resolve();
    let bridge = window.global::<EditorBridge>();
    let leaves = state
        .layout()
        .leaves
        .iter()
        .map(|leaf| leaf_slot(state.leaf(leaf)))
        .collect();
    let splitters: Vec<SplitterSlot> = state.layout().splitters.iter().map(splitter_slot).collect();
    bridge.set_dock_leaves(persistent_model(bridge.get_dock_leaves(), leaves));
    bridge.set_dock_splitters(persistent_model(bridge.get_dock_splitters(), splitters));
    let menu = state
        .window_menu_entries()
        .into_iter()
        .map(window_menu_entry)
        .collect();
    bridge.set_window_menu(persistent_model(bridge.get_window_menu(), menu));
}

fn leaf_slot(leaf: DockLeaf) -> LeafSlot {
    LeafSlot {
        x: leaf.x,
        y: leaf.y,
        w: leaf.w,
        h: leaf.h,
        tabs: ModelRc::new(VecModel::from(
            leaf.tabs
                .into_iter()
                .map(|tab| TabSlot {
                    panel_id: tab.panel_id.into(),
                    title: tab.title.into(),
                    short_title: tab.short_title.into(),
                    active: tab.active,
                })
                .collect::<Vec<_>>(),
        )),
        selected_panel: leaf.selected_panel.into(),
        selected_panel_known: leaf.selected_panel_known,
        empty: leaf.empty,
    }
}

pub(crate) fn window_menu_entry(entry: WindowMenuEntry) -> crate::WindowMenuEntry {
    crate::WindowMenuEntry {
        id: entry.id.into(),
        title: entry.title.into(),
        open: entry.open,
        closable: entry.closable,
    }
}
