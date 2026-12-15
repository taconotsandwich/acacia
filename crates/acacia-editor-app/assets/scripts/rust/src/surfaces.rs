use std::collections::BTreeMap;

use acacia_core::{Entity, Resource};
use acacia_ui_api::UiElementId;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SurfaceKind {
    World,
    WorldOverlay,
    AssetPreview,
    AssetOverlay,
    GameView,
}

impl SurfaceKind {
    pub fn panel(self) -> &'static str {
        match self {
            Self::World | Self::WorldOverlay => "viewport",
            Self::AssetPreview | Self::AssetOverlay => "asset-preview",
            Self::GameView => "game-view",
        }
    }

    pub const ALL: [(Self, &'static str); 5] = [
        (Self::World, "world-surface"),
        (Self::WorldOverlay, "world-overlay"),
        (Self::AssetPreview, "asset-preview-surface"),
        (Self::AssetOverlay, "asset-preview-overlay"),
        (Self::GameView, "game-surface"),
    ];
}

#[derive(Clone, Copy)]
pub struct SurfaceTarget {
    pub canvas: Entity,
    pub element: UiElementId,
    pub kind: SurfaceKind,
    pub width: f32,
    pub height: f32,
}

pub struct EditorSurfaces {
    pub targets: Vec<SurfaceTarget>,
    pub viewport_view: (i32, bool),
    pub viewport_follows_game_camera_effects: bool,
    /// What the Game View camera reported when it last rendered, empty
    /// until it has.
    pub camera_status: String,
    pub metrics: acacia_editor_host::render_coordinator::tick::EditorSurfaceMetrics,
    pub ui_designer: crate::ui_designer::UIDesignerBridge,
    pub component_gui_heights: BTreeMap<String, f32>,
    pub component_gui_heights_generation: u64,
}
impl Resource for EditorSurfaces {}

impl Default for EditorSurfaces {
    fn default() -> Self {
        Self {
            targets: Vec::new(),
            viewport_view: (0, false),
            viewport_follows_game_camera_effects: false,
            camera_status: String::new(),
            metrics: acacia_editor_host::render_coordinator::tick::EditorSurfaceMetrics {
                world: None,
                asset_preview: None,
                game_view: None,
            },
            ui_designer: crate::ui_designer::UIDesignerBridge::default(),
            component_gui_heights: BTreeMap::new(),
            component_gui_heights_generation: 0,
        }
    }
}
