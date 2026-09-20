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

#[derive(Default)]
pub struct EditorSurfaces {
    pub targets: Vec<SurfaceTarget>,
}
impl Resource for EditorSurfaces {}
