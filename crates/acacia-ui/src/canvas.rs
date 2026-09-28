use acacia_core::Entity;
use acacia_ecs::Component;
use acacia_loader::Handle;
use acacia_window::WindowId;

use acacia_ui_core::CompiledUiDocument;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderMode {
    ScreenSpaceOverlay,
    ScreenSpaceCamera,
    WorldSpace,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasScaleMode {
    ConstantPixelSize,
    ScaleWithScreenSize,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CanvasScreenMatchMode {
    MatchWidthOrHeight,
    Expand,
    Shrink,
}

#[derive(Component)]
pub struct UICanvas {
    pub document: Handle<CompiledUiDocument>,
    pub mode: RenderMode,
    pub scale_mode: CanvasScaleMode,
    pub target_window: WindowId,
    pub sort_order: i32,
    /// Camera entity for `ScreenSpaceCamera` mode. Required for screen-space
    /// camera canvases; overlay and world-space canvases ignore it.
    pub target_camera: Option<Entity>,
    /// Placement entity for `WorldSpace` mode. Required for world-space
    /// canvases; the entity must carry either a 2D or 3D authored transform.
    pub world_placement: Option<Entity>,
    pub reference_resolution: [f32; 2],
    pub screen_match_mode: CanvasScreenMatchMode,
    pub match_width_or_height: f32,
    pub pixels_per_unit: f32,
    pub world_size: [f32; 2],
    pub depth_test: bool,
    pub face_camera: bool,
}

impl acacia_ecs::EnableableComponent for UICanvas {}
