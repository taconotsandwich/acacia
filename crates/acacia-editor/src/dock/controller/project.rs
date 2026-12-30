use std::path::PathBuf;

use crate::panels::PanelAvailability;

use super::{DockState, ManagedPanelDescriptor};
use crate::dock::{persist, registry};

impl DockState {
    /// Point persistence at a project root and restore a saved layout.
    /// A missing file uses the factory tree; an invalid file is rejected and
    /// reported before the factory tree remains active.
    ///
    /// Panels saved as floating are restored into the `floating` set here; the
    /// caller recreates a real window for each (see [`DockState::floating_panels`]).
    pub fn bind_project(&mut self, project_root: PathBuf) -> std::io::Result<()> {
        self.drag = None;
        self.splitter_drag = None;
        self.tree = registry::default_tree_for_availability(&self.available_builtin_panels);
        self.floating.clear();
        self.floating_origin.clear();
        self.layout_root = Some(project_root.clone());
        let restored = match &self.user_paths {
            Some(paths) => persist::load(
                paths,
                &project_root,
                &self.available_builtin_panels,
                &self.managed_panels,
            ),
            None => Ok(None),
        };
        let result = restored.map(|layout| {
            if let Some(layout) = layout {
                self.tree = layout.tree;
                self.floating = layout.floating;
                self.auto_horizontal = false;
                self.auto_vertical = false;
            } else {
                self.auto_horizontal = true;
                self.auto_vertical = true;
            }
        });
        self.select_default_panel();
        self.resolve();
        result
    }

    pub fn set_panel_availability(&mut self, availability: PanelAvailability) {
        self.drag = None;
        self.splitter_drag = None;
        self.auto_horizontal = true;
        self.auto_vertical = true;
        self.available_builtin_panels = availability;
        self.tree = registry::default_tree_for_availability(&self.available_builtin_panels);
        self.floating.clear();
        self.floating_origin.clear();
        self.select_default_panel();
    }

    pub fn set_managed_panels(&mut self, panels: Vec<ManagedPanelDescriptor>) {
        self.managed_panels = panels
            .into_iter()
            .filter(|panel| crate::panels::descriptor(panel.id.as_str()).is_none())
            .collect();
    }

    /// The loaded panels currently torn out into their own floating OS windows,
    /// in restore order. Dormant unloaded extension panels remain in `floating`
    /// for persistence without requesting OS windows until their extension loads.
    pub fn floating_panels(&self) -> Vec<String> {
        self.floating
            .iter()
            .filter(|panel| self.is_known_panel(panel))
            .cloned()
            .collect()
    }

    /// The global user state paths the editor keeps per-project view state
    /// under, or `None` when persistence is off (e.g. in tests).
    pub fn user_paths(&self) -> Option<&acacia_paths::AcaciaPaths> {
        self.user_paths.as_ref()
    }

    /// Persist the current layout, returning failures for the host to report.
    pub fn save(&self) -> std::io::Result<()> {
        if let (Some(paths), Some(root)) = (&self.user_paths, &self.layout_root) {
            persist::save(paths, root, &self.tree, &self.floating)?;
        }
        Ok(())
    }

    /// Reset to the factory layout (the Reset Layout menu action).
    pub fn reset(&mut self) {
        self.drag = None;
        self.splitter_drag = None;
        self.auto_horizontal = true;
        self.auto_vertical = true;
        self.tree = registry::default_tree_for_availability(&self.available_builtin_panels);
        self.floating.clear();
        self.floating_origin.clear();
        self.select_default_panel();
    }
}
