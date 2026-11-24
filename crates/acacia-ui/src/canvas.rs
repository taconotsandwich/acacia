use acacia_core::{Entity, RemovalPolicy};
use acacia_ecs::{Component, World};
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
    /// A CSS pixel is 1/96 inch on the monitor the canvas is drawn on, read
    /// from the monitor's density; a monitor that reports none falls back to
    /// one CSS pixel per logical pixel, as `ConstantPixelSize` lays out.
    ConstantPhysicalSize,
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
///
/// [`set_canvas_mount`] sets one, and refuses a mount that would draw a canvas
/// inside itself. A mount places the canvas it is on, so removing the canvas
/// removes the mount with it.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct UICanvasMount {
    pub host: Entity,
    pub element: UiElementId,
}

/// Why [`set_canvas_mount`] refused a mount. The canvas keeps the mount it
/// had.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UiCanvasMountRefusal {
    /// The entity to mount is not a live canvas.
    NotACanvas,
    /// The host is not a live canvas.
    HostNotACanvas,
    /// The mount names no element of the host.
    NoElement,
    /// The host is the canvas itself, or is drawn inside it through a chain
    /// of mounts, so the canvas would be drawn inside itself.
    Cycle,
}

impl std::fmt::Display for UiCanvasMountRefusal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::NotACanvas => "the entity is not a live canvas",
            Self::HostNotACanvas => "the mount host is not a live canvas",
            Self::NoElement => "the mount must name an element",
            Self::Cycle => "the mount would draw the canvas inside itself",
        })
    }
}

impl std::error::Error for UiCanvasMountRefusal {}

/// Mount `canvas` at an element of another canvas, or with `None` draw it on
/// its own window again.
///
/// A canvas is never drawn inside itself: a host that is the canvas, or that
/// is mounted in it through any chain of mounts, is refused, and so is a host
/// that is not a live canvas and a mount that names no element. A refused
/// mount leaves the canvas as it was.
pub fn set_canvas_mount(
    world: &mut World,
    canvas: Entity,
    mount: Option<UICanvasMount>,
) -> Result<(), UiCanvasMountRefusal> {
    if !is_canvas(world, canvas) {
        return Err(UiCanvasMountRefusal::NotACanvas);
    }
    let Some(mount) = mount else {
        world.remove_component::<UICanvasMount>(canvas);
        return Ok(());
    };
    if !is_canvas(world, mount.host) {
        return Err(UiCanvasMountRefusal::HostNotACanvas);
    }
    if mount.element.is_none() {
        return Err(UiCanvasMountRefusal::NoElement);
    }
    // Out from the host through the canvases it is drawn in. A loop set some
    // other way, which `canvas` is not on, is walked round once.
    let mut walked = Vec::new();
    let mut current = Some(mount.host);
    while let Some(outer) = current {
        if outer == canvas {
            return Err(UiCanvasMountRefusal::Cycle);
        }
        if walked.contains(&outer) {
            break;
        }
        walked.push(outer);
        current = world
            .get_component::<UICanvasMount>(outer)
            .map(|outer| outer.host);
    }
    world.insert(canvas, mount);
    Ok(())
}

/// Whether `entity` is alive and carries a canvas.
fn is_canvas(world: &World, entity: Entity) -> bool {
    world.is_alive(entity) && world.get_component::<UICanvas>(entity).is_some()
}

/// Register the canvas components on `world`, a mount going with the canvas
/// it places whenever that canvas is removed.
pub fn register_canvas_components(world: &mut World) {
    let canvas = world.register_component::<UICanvas>("UICanvas");
    let mount = world.register_component::<UICanvasMount>("UICanvasMount");
    let placed = world.component_registry().get(mount).is_some_and(|info| {
        info.required_components
            .iter()
            .any(|required| required.type_id == canvas)
    });
    if placed {
        return;
    }
    // No default: a mount alone adds no canvas, it is only removed with one.
    let mut registry = world.component_registry_mut();
    registry.add_required_by_id(mount, canvas, "UICanvas", None, RemovalPolicy::Cascade);
    registry.rebuild_required_by();
}
