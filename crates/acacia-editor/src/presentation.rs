pub mod activity;
pub mod asset_inspector;
pub mod asset_structure;
pub mod assets;
pub mod hierarchy;
pub mod inspector;
pub mod options;
#[cfg(feature = "editor-package-acacia-ui")]
pub mod ui_document;

use std::collections::HashSet;

/// Editor view state is independent of widgets and is not part of undo history.
/// Shared panels retain this state when moved between native windows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EditorPresentation {
    pub hierarchy: TreeView,
    pub inspector: InspectorView,
    pub asset_structure: TreeView,
    pub profiler: ProfilerView,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TreeView {
    pub filter: String,
    pub collapsed: HashSet<String>,
    pub anchor: String,
}

impl TreeView {
    pub fn toggle(&mut self, id: &str) {
        if !self.collapsed.remove(id) {
            self.collapsed.insert(id.to_owned());
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct InspectorView {
    pub component_filter: String,
    pub reference: ReferencePicker,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReferencePicker {
    pub kind: String,
    pub asset_kind: String,
    pub tree: TreeView,
}

impl ReferencePicker {
    pub fn open(&mut self, kind: &str, asset_kind: &str) {
        *self = Self {
            kind: kind.to_owned(),
            asset_kind: asset_kind.to_owned(),
            ..Self::default()
        };
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProfilerView {
    pub selected: Option<u64>,
    pub follow_live: bool,
    pub enabled: bool,
}

impl Default for ProfilerView {
    fn default() -> Self {
        Self {
            selected: None,
            follow_live: true,
            enabled: true,
        }
    }
}

impl ProfilerView {
    pub fn select_frame(&mut self, frame: u64) {
        self.selected = Some(frame);
        self.follow_live = false;
    }
}

#[cfg(test)]
#[path = "tests/presentation/mod.rs"]
mod tests;
