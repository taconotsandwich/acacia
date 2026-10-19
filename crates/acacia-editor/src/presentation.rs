pub mod activity;
pub mod animation;
pub mod asset_inspector;
pub mod asset_structure;
pub mod assets;
pub mod build;
mod views;
pub use views::AssetBrowserView;
pub mod hierarchy;
pub mod inspector;
pub mod options;
pub mod preview;
pub mod rename;
pub mod selection;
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
    pub profiler: ProfilerView,
    pub game_view: GameViewSettings,
    pub build: build::BuildView,
    #[cfg(feature = "editor-package-acacia-ui")]
    pub ui_preview_mode: preview::UiDocumentPreviewMode,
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

/// Which of [`GameViewSettings::sizes`] the Game View gives the game. It
/// starts on the player's window size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GameViewSettings {
    pub profile_index: i32,
}

impl Default for GameViewSettings {
    fn default() -> Self {
        Self { profile_index: 1 }
    }
}

impl GameViewSettings {
    /// The sizes the Game View offers, as Unity's Game View does: the view's
    /// own size, and the window size `player` the project's player settings
    /// give the built player.
    pub fn sizes((width, height): (u32, u32)) -> [GameViewSize; 2] {
        [GameViewSize::Free, GameViewSize::Player { width, height }]
    }

    /// The offered size `profile_index` names, if it names one.
    pub fn size(&self, player: (u32, u32)) -> Option<GameViewSize> {
        let index = usize::try_from(self.profile_index).ok()?;
        Self::sizes(player).get(index).copied()
    }
}

/// A size the Game View gives the game.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameViewSize {
    /// The view's own size, at its display scale.
    Free,
    /// The player's window size in logical pixels, letterboxed into the view
    /// at its display scale.
    Player { width: u32, height: u32 },
}

impl GameViewSize {
    pub fn label(self) -> String {
        match self {
            Self::Free => "Free".to_owned(),
            Self::Player { width, height } => format!("Player ({width} x {height})"),
        }
    }

    /// Width over height, or `None` for a free size, which takes the view's
    /// shape.
    pub fn aspect(self) -> Option<f32> {
        match self {
            Self::Free => None,
            Self::Player { width, height } => Some(width.max(1) as f32 / height.max(1) as f32),
        }
    }
}

pub mod commands;
