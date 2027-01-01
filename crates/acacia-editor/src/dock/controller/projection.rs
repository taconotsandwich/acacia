use super::DockState;
use crate::dock::{registry, solve::LeafLayout};

#[derive(Clone, Debug, PartialEq)]
pub struct DockLeaf {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub tabs: Vec<DockTab>,
    pub selected_panel: String,
    pub selected_panel_known: bool,
    pub empty: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DockTab {
    pub panel_id: String,
    pub title: String,
    pub short_title: String,
    pub active: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowMenuEntry {
    pub id: String,
    pub title: String,
    pub open: bool,
    pub closable: bool,
}

impl DockState {
    pub fn leaf(&self, leaf: &LeafLayout) -> DockLeaf {
        let tabs = leaf
            .tabs
            .iter()
            .enumerate()
            .map(|(index, panel)| DockTab {
                panel_id: panel.clone(),
                title: self.title_for(panel),
                short_title: self.short_title_for(panel),
                active: index == leaf.selected,
            })
            .collect();
        let selected_panel = leaf.tabs.get(leaf.selected).cloned().unwrap_or_default();
        let selected_panel_known = registry::is_registered_panel(&selected_panel);
        DockLeaf {
            x: leaf.rect.x(),
            y: leaf.rect.y(),
            w: leaf.rect.width(),
            h: leaf.rect.height(),
            tabs,
            selected_panel,
            selected_panel_known,
            empty: leaf.tabs.is_empty(),
        }
    }
}
