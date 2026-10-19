use acacia_core::Entity;
use acacia_ecs::Component;
use acacia_loader::Handle;
use acacia_window::WindowId;

use acacia_ui_api::UiElementId;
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
#[component(enableable)]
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

/// Mounts a canvas at an element of another canvas, the way a component
/// container embeds a component inside a host.
///
/// A canvas carrying this is laid out in the content box of `element`, an
/// element of the canvas on `host`: that box is its viewport, its viewport
/// units are hundredths of it, and it follows the box as the host lays out,
/// scrolls and resizes. It is drawn on the window its host is drawn on, in
/// the host's paint order at that element, so whatever the host paints later
/// stays above it. Its own popups are the window's: they are placed against
/// the window, drawn over everything the host draws and pointed at wherever
/// they are. Where canvases mounted at one element, or at elements one inside
/// another, overlap, the one drawn over the others takes the pointer; one
/// mounted at an element is drawn over those mounted inside it. Tab walks the
/// canvas where the element is in the host's order, after what the element
/// holds. While mounted, the canvas's own window, render mode, scale mode and
/// sort order are not read.
///
/// An element that is not shown, a handle that no longer names an element of
/// the host, or a host that is not placed itself leaves the canvas laid out in
/// nothing, drawing nothing. Element handles are runtime identities, so a
/// mount is not saved with a scene.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct UICanvasMount {
    pub host: Entity,
    pub element: UiElementId,
}
