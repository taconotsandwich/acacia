use super::projection::{persistent_model, splitter_slot};
use crate::{EditorBridge, LeafSlot, MainWindow, SplitterSlot, TabSlot};
use acacia_editor::dock::controller::{DockLeaf, DockState, WindowMenuEntry};
use slint::{ComponentHandle, Model};

pub fn push_models(state: &mut DockState, window: &MainWindow) {
    state.resolve();
    let bridge = window.global::<EditorBridge>();
    let previous = bridge.get_dock_leaves();
    let leaves = state
        .layout()
        .leaves
        .iter()
        .enumerate()
        .map(|(index, leaf)| leaf_slot(state.leaf(leaf), previous.row_data(index)))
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

fn leaf_slot(leaf: DockLeaf, previous: Option<LeafSlot>) -> LeafSlot {
    // Replacing a nested model destroys its tab delegates and their captured
    // pointer. Keep the model while the ordered panel identities are unchanged.
    let tabs = previous
        .filter(|previous| {
            previous.tabs.row_count() == leaf.tabs.len()
                && previous
                    .tabs
                    .iter()
                    .zip(&leaf.tabs)
                    .all(|(before, after)| before.panel_id.as_str() == after.panel_id)
        })
        .map(|previous| previous.tabs)
        .unwrap_or_default();
    LeafSlot {
        x: leaf.x,
        y: leaf.y,
        w: leaf.w,
        h: leaf.h,
        tabs: persistent_model(
            tabs,
            leaf.tabs
                .into_iter()
                .map(|tab| TabSlot {
                    panel_id: tab.panel_id.into(),
                    title: tab.title.into(),
                    short_title: tab.short_title.into(),
                    active: tab.active,
                })
                .collect::<Vec<_>>(),
        ),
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
