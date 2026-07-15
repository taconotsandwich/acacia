use std::path::PathBuf;

use super::{DockState, ManagedPanelDescriptor};
use crate::dock::{persist, registry};

impl DockState {
    /// Point persistence at a project root and restore any saved current-v1
    /// layout. Falls back to the factory tree when the saved file is absent or
    /// invalid.
    ///
    /// Panels saved as floating are restored into the `floating` set here; the
    /// caller recreates a real window for each (see [`DockState::floating_panels`]).
    pub fn bind_project(&mut self, project_root: PathBuf) {
        self.tree = registry::default_tree_for_availability(&self.available_builtin_panels);
        self.floating.clear();
        if let Some(paths) = &self.user_paths {
            if let Some(restored) =
                persist::load(paths, &project_root, &self.available_builtin_panels)
            {
                self.tree = restored.tree;
                self.floating = restored.floating;
            }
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
        if let (Some(paths), Some(root)) = (&self.user_paths, &self.layout_root) {
            if let Err(err) = persist::save(paths, root, &self.tree, &self.floating) {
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
}
