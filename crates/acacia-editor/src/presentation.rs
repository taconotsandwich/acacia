pub mod activity;
pub mod animation;
pub mod asset_inspector;
pub mod asset_structure;
pub mod assets;
pub mod build;
#[cfg(feature = "editor-package-acacia-animation3d")]
pub mod clip_preview;
#[cfg(feature = "editor-package-acacia-animation3d")]
pub mod montage;
#[cfg(feature = "editor-package-acacia-animation3d")]
pub mod motion_database;
#[cfg(feature = "editor-package-acacia-animation3d")]
pub mod retarget;
mod views;
pub use views::AssetBrowserView;
pub mod hierarchy;
pub mod inspector;
pub mod options;
pub mod preview;
pub mod rename;
pub mod selection;
#[cfg(all(
    feature = "editor-package-acacia-animation2d",
    feature = "editor-package-acacia-animation3d"
))]
pub(crate) mod sprite_preview;
pub mod timeline;
pub mod tree_drag;
#[cfg(feature = "editor-package-acacia-ui")]
pub mod ui_document;

use std::collections::HashSet;

/// Editor view state is independent of widgets and is not part of undo history.
/// Shared panels retain this state when moved between native windows.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct EditorPresentation {
    pub rename: Option<rename::RenameSession>,
    pub hierarchy: TreeView,
    pub reparent_marked_node: String,
    pub inspector: InspectorView,
    pub asset_structure: TreeView,
    pub assets: AssetBrowserView,
    pub structure_selection: AssetElementSelection,
    #[cfg(feature = "editor-package-acacia-animation3d")]
    pub skeleton_preview_mode: crate::state::SkeletonPreviewMode,
    pub profiler: ProfilerView,
    pub game_view: GameViewSettings,
    pub build: build::BuildView,
    /// Transient selection/display only; all bake settings remain in LightingBakeProfile.
    pub lighting_profile: Option<String>,
    pub show_texel_density: bool,
    pub lighting_status: String,
    #[cfg(feature = "editor-package-acacia-ui")]
    pub ui_preview_mode: preview::UiDocumentPreviewMode,
    /// What the Asset Preview panel shows of a provider's preview.
    pub asset_preview: Option<preview::provider::AssetPreviewStatus>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TreeView {
    pub filter: String,
    pub collapsed: HashSet<String>,
    pub anchor: String,
    pub(crate) drag: Option<tree_drag::TreeDrag>,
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
    pub field_feedback: inspector::FieldFeedback,
    pub component_filter: String,
    /// The project-settings search: only the settings sections that match it
    /// show.
    pub settings_search: String,
    pub reference: ReferencePicker,
    pub ui_document: UiDocumentView,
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
}

impl Default for ProfilerView {
    fn default() -> Self {
        Self {
            selected: None,
            follow_live: true,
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AssetElementSelection {
    pub asset_id: String,
    pub element_id: String,
}

impl AssetElementSelection {
    pub fn select(&mut self, asset_id: &str, element_id: &str) {
        self.asset_id = asset_id.to_owned();
        self.element_id = element_id.to_owned();
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UiDocumentView {
    pub selection: AssetElementSelection,
    pub collapsed: bool,
}

impl EditorPresentation {
    pub(crate) fn reconcile_selection(&mut self, snapshot: &crate::state::EditorPanelSnapshot) {
        if self.structure_selection.asset_id != snapshot.selected_asset_id {
            self.structure_selection
                .select(&snapshot.selected_asset_id, "");
        }
        #[cfg(feature = "editor-package-acacia-ui")]
        if let Some(asset) = ui_document::ui_document_target_asset(snapshot) {
            if self.inspector.ui_document.selection.asset_id != asset.id {
                self.inspector.ui_document.selection.select(&asset.id, "");
            }
        } else {
            self.inspector.ui_document = UiDocumentView::default();
        }
    }

    pub fn select_structure(&mut self, asset_id: &str, element_id: &str) {
        self.structure_selection.select(asset_id, element_id);
    }

    pub fn select_ui_element(&mut self, asset_id: &str, element_id: &str) {
        self.select_structure(asset_id, element_id);
        self.inspector
            .ui_document
            .selection
            .select(asset_id, element_id);
    }
}

pub mod play;

pub mod game_view;
pub use game_view::{GameViewSettings, GameViewSize};

pub mod commands;
