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
pub(crate) mod role_view;
pub mod selection;
pub mod timeline;
pub mod tree_drag;

use acacia_api_desc::RoleScope;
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
    pub skeleton_preview_mode: crate::state::SkeletonPreviewMode,
    pub profiler: ProfilerView,
    pub game_view: GameViewSettings,
    pub build: build::BuildView,
    /// Transient selection/display only; all bake settings remain in LightingBakeProfileAsset.
    pub lighting_profile: Option<String>,
    pub show_texel_density: bool,
    pub lighting_status: String,
    pub ui_preview_mode: preview::UIDocumentPreviewMode,
    /// What the Asset Preview panel shows of a provider's preview.
    pub asset_preview: Option<preview::provider::AssetPreviewStatus>,
    /// Whether the editor's World View draws 3D, so the 3D previews render.
    pub renders_3d: bool,
    /// Whether 2D World View drags snap to `1 / PPU` art-pixel boundaries.
    pub pixel_snap_2d: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TreeView {
    pub filter: String,
    /// The game the Hierarchy is viewed as: what a game of this role would
    /// not load is dimmed. `Any` views it as both and dims nothing.
    pub role: RoleScope,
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
    pub asset_detail: AssetDetailView,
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
    pub target: acacia_profiler::ProfilerTarget,
    pub target_pinned: bool,
    pub gpu_profiling: bool,
    pub detail_level: acacia_profiler::ProfilerDetailLevel,
    pub selected: Option<u64>,
    pub follow_live: bool,
}

impl Default for ProfilerView {
    fn default() -> Self {
        Self {
            target: acacia_profiler::ProfilerTarget::EditorViewport,
            target_pinned: false,
            gpu_profiling: acacia_profiler::ProfilerConfig::default().gpu_profiling,
            detail_level: acacia_profiler::ProfilerDetailLevel::Standard,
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

    /// Switches target explicitly (pinning it against automatic Play switches)
    /// and clears stale frame selection when the target changes so frame IDs
    /// from different processes never collide.
    pub fn set_target(&mut self, target: acacia_profiler::ProfilerTarget, pinned: bool) {
        if self.target != target {
            self.selected = None;
            self.target = target;
        }
        self.target_pinned = pinned;
    }

    /// Auto-switches between `EditorViewport` and `PlayMode` on Play transitions
    /// unless pinned by the user or inspecting a `Remote` player.
    pub fn auto_switch_play(&mut self, play_active: bool) -> bool {
        use acacia_profiler::ProfilerTarget;
        if self.target_pinned || self.target == ProfilerTarget::Remote {
            return false;
        }
        let next = if play_active {
            if self.target == ProfilerTarget::EditorViewport {
                ProfilerTarget::PlayMode
            } else {
                return false;
            }
        } else if self.target == ProfilerTarget::PlayMode {
            ProfilerTarget::EditorViewport
        } else {
            return false;
        };
        self.set_target(next, false);
        true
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
pub struct AssetDetailView {
    pub selection: AssetElementSelection,
    pub collapsed: bool,
}

impl EditorPresentation {
    pub(crate) fn reconcile_selection(&mut self, snapshot: &crate::state::EditorPanelSnapshot) {
        if self.structure_selection.asset_id != snapshot.selected_asset_id {
            self.structure_selection.select(&snapshot.selected_asset_id, "");
        }
        if let Some(asset) = crate::package::asset_inspectors()
            .into_iter()
            .find_map(|provider| (provider.target_asset)(snapshot))
        {
            if self.inspector.asset_detail.selection.asset_id != asset.id {
                self.inspector.asset_detail.selection.select(&asset.id, "");
            }
        } else {
            self.inspector.asset_detail = AssetDetailView::default();
        }
    }

    pub fn select_structure(&mut self, asset_id: &str, element_id: &str) {
        self.structure_selection.select(asset_id, element_id);
    }

    pub fn select_asset_element(&mut self, asset_id: &str, element_id: &str) {
        self.select_structure(asset_id, element_id);
        self.inspector.asset_detail.selection.select(asset_id, element_id);
    }
}

pub mod play;

pub mod game_view;
pub use game_view::{GameViewSettings, GameViewSize};

pub mod commands;
