//! Live engine render driver for the editor viewport.
//!
//! Builds a windowless `acacia` `App` with the shell's world-view plugin set,
//! loads the editor's current node file into it, and
//! renders it from an interactive editor camera to an offscreen `FrameTarget`.
//! Each frame is read back to CPU bytes with a pending GPU map and handed to
//! Slint as an ordinary image once ready.
//!
//! No shared wgpu device is involved: the engine keeps its own wgpu version and
//! the bytes are uploaded into Slint as an ordinary image (Slint 1.16 has no GPU
//! texture-import path, so CPU readback is the only option). The seam between the
//! engine and the UI is therefore a per-frame GPU->CPU->GPU round trip.
//!
//! Geometry is loaded only from real node data and the project's import cache.
//! Missing meshes stay missing; the viewport reports that state instead of
//! drawing stand-ins that could be mistaken for authored content.

use std::collections::HashMap;
use std::path::PathBuf;

#[path = "viewport/assets.rs"]
mod assets;
#[path = "viewport/camera.rs"]
mod camera;
#[path = "viewport/display.rs"]
mod display;
#[path = "viewport/drawing.rs"]
mod drawing;
#[path = "viewport/gizmo.rs"]
mod gizmo;
#[path = "viewport/grid.rs"]
mod grid;
#[path = "viewport/guides.rs"]
mod guides;
#[path = "viewport/interaction.rs"]
mod interaction;
#[path = "viewport/navigation.rs"]
mod navigation;
#[cfg(feature = "editor-package-acacia-render2d")]
#[path = "viewport/picking2d.rs"]
mod picking2d;
#[path = "viewport/picking3d.rs"]
mod picking3d;
#[path = "viewport/presentation.rs"]
mod presentation;
#[path = "viewport/profiler.rs"]
mod profiler;
#[path = "viewport/readback.rs"]
mod readback;
#[path = "viewport/rendering.rs"]
mod rendering;
#[path = "viewport/screen_camera_preview.rs"]
mod screen_camera_preview;
#[path = "viewport/selection.rs"]
mod selection;
#[path = "viewport/selection_overlay.rs"]
mod selection_overlay;
#[path = "viewport/sizing.rs"]
mod sizing;
#[path = "viewport/startup.rs"]
mod startup;
#[path = "viewport/surfaces.rs"]
mod surfaces;
#[path = "viewport/transforms.rs"]
mod transforms;
#[cfg(all(test, feature = "editor-package-acacia-ui"))]
#[path = "viewport/ui_debug.rs"]
mod ui_debug;
#[path = "viewport/world_loading.rs"]
mod world_loading;

use acacia_core::Entity;
#[cfg(test)]
use acacia_ecs::LocalTransform2D;
#[cfg(test)]
use acacia_editor_runtime::RuntimeUiCanvasSnapshot;
#[cfg(test)]
use acacia_gizmos::GizmoAxis;
use acacia_gizmos::GizmoTool;
#[cfg(test)]
use acacia_node::{Transform2DData, Transform3DData};
use acacia_render::frame_target::FrameTarget;
#[cfg(test)]
use acacia_window::{WindowState, Windows};
#[cfg(all(test, feature = "editor-package-acacia-ui"))]
use assets::read_html_source_from_registry;
use camera::RenderSurface;
pub use camera::{EditorCamera, ViewportViewMode};
#[cfg(all(test, feature = "editor-package-acacia-render2d"))]
use drawing::draw_editor_2d_grid;
#[cfg(all(test, feature = "editor-package-acacia-ui"))]
use drawing::draw_screen_rect;
#[cfg(test)]
use drawing::restore_rgba_rect;
use gizmo::GizmoDrag;
pub use gizmo::TransformValues;
#[cfg(test)]
use gizmo::{EDITOR_GIZMO_2D_X, EDITOR_GIZMO_2D_Y};
#[cfg(test)]
use glam::Mat4;
use glam::Vec2;
#[cfg(test)]
use picking3d::ray_aabb;
#[cfg(test)]
use picking3d::{camera_ray_through_pixel, ray_aabb_world};
#[cfg(test)]
use readback::contain_rgba_nearest;
use readback::PendingViewportReadback;
#[cfg(test)]
use readback::{is_debug_magenta_contaminated, is_debug_magenta_frame, is_transparent_frame};
use screen_camera_preview::ScreenCameraPreviewTarget;

pub struct ViewportRenderer {
    app: acacia_app::App,
    camera: Entity,
    #[cfg(feature = "editor-package-acacia-render2d")]
    editor_camera_2d: Entity,
    editor_camera: EditorCamera,
    editor_camera_2d_position: Vec2,
    editor_camera_2d_world_height: Option<f32>,
    screen_camera_preview_target: Option<ScreenCameraPreviewTarget>,
    target: FrameTarget,
    width: u32,
    height: u32,
    gpu_ready: bool,
    /// Entities spawned by the most recent world load, despawned on the next
    /// `reload_world` so the viewport never accumulates stale geometry. The
    /// persistent editor camera (spawned in `new`) is never in this set.
    world_entities: Vec<Entity>,
    /// Maps each spawned world node back to its authoring node id, so a
    /// left-click pick (`pick_node_at`) resolves to the id `World.Selection.Set`
    /// expects. Rebuilt on every `set_world`/`reload_world`.
    entity_to_node: HashMap<Entity, String>,
    /// The project's per-profile mesh import cache directory
    /// (`<project>/.acacia-cache/imports/<profile>`), set by the shell once the
    /// project is known. When absent, mesh references remain unresolved.
    mesh_cache_dir: Option<PathBuf>,
    /// The project root directory, set by the shell alongside `mesh_cache_dir`.
    /// Used to resolve material source bytes from `assets.registry` when a
    /// referenced material is absent from the import cache. When absent,
    /// materials only resolve through the cache.
    project_root: Option<PathBuf>,
    /// The three persistent gizmo axis-handle entities (X, Y, Z), spawned once in
    /// `new` and kept out of `world_entities` so they survive `reload_world` like
    /// the editor camera. Hidden (MeshRenderer disabled) until a node is selected.
    gizmo_axes: [Entity; 3],
    /// Small endpoint caps for the gizmo axes so the handles read as arrows
    /// instead of only stretched boxes.
    gizmo_tips: [Entity; 3],
    /// Active manipulation tool; selects translate / rotate / scale on drag.
    gizmo_tool: GizmoTool,
    /// Whether the transform gizmo is shown + grabbable. False in the toolbar's
    /// Select tool, where a click only picks (no manipulation handles).
    gizmo_visible: bool,
    /// The selected node id (mirrored from the host each frame) whose world
    /// transform the gizmo follows; `None` hides the gizmo.
    selected_node: Option<String>,
    /// The in-progress gizmo drag, if any.
    gizmo_drag: Option<GizmoDrag>,
    /// The persistent ground-grid overlay entity (always visible), spawned in
    /// `new` and kept out of world_entities; excluded from picking.
    grid_entity: Entity,
    /// Explicit authoring camera mode. 3D keeps Z/perspective/orbit; 2D uses the
    /// flat XY editor camera when the world has 2D-renderable content.
    view_mode: ViewportViewMode,
    /// False until the user chooses a view mode. While false, a 2D-only loaded
    /// world may select the flat view initially so it does not open blank.
    view_mode_locked: bool,
    /// Console command registry (builtins + node commands). Held as a sibling of
    /// `app` so `execute_command` can pass `&mut app.world` without aliasing a
    /// world resource. Commands target the edit-time preview world.
    command_registry: acacia_console::CommandRegistry,
    /// Set once a tick panics: the world is left mid-unwind, so further updates
    /// are skipped (the viewport freezes on a blank frame) rather than re-ticking
    /// a corrupted `App`.
    poisoned: bool,
    /// Last completed viewport frame. Returned immediately while the next GPU
    /// readback is still pending so the Slint event loop never blocks in
    /// `Device::poll(wait_indefinitely())`.
    last_frame: Vec<u8>,
    pending_readback: Option<PendingViewportReadback>,
    completed_readbacks: u64,
    scale_factor: f64,
    current_surface: RenderSurface,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct ViewportDebugStats {
    pub cameras_2d: usize,
    pub global_transforms_2d: usize,
    pub sprite_renderers: usize,
    pub sprite_catalog_hits: usize,
    pub sprite_loaded: usize,
    pub collected_sprites: usize,
    pub prepared_sprites: usize,
    pub prepared_atlases: usize,
    pub prepared_placeholder_atlases: usize,
    pub prepared_viewable_atlases: usize,
    pub prepared_alpha_max: u8,
    pub first_sprite_x: f32,
    pub first_sprite_y: f32,
    pub tilemaps: usize,
    pub tile_catalog_hits: usize,
    pub tile_loaded: usize,
    pub asset_preload_sprites: usize,
    pub asset_preload_anim_clips: usize,
    pub asset_preload_tilesets: usize,
    pub asset_preload_tile_data: usize,
    pub asset_loading: usize,
    pub asset_failed: usize,
    pub asset_missing: usize,
    pub prepared_tilemaps: usize,
    pub prepared_tile_cells: usize,
    pub prepared_nonzero_tiles: usize,
    pub prepared_tile_atlases: usize,
    pub prepared_tile_viewable_atlases: usize,
    pub sprite_render_resources: bool,
    pub sprite_view_buffer: bool,
    pub sprite_prepared_frame: bool,
    pub sprite_instance_buffer: bool,
    pub tilemap_render_resources: bool,
    pub fullscreen_pipeline: bool,
    pub readback_pending: bool,
    pub completed_readbacks: u64,
}

/// Opaque-black RGBA8 buffer of the given size.
fn opaque_black(width: u32, height: u32) -> Vec<u8> {
    let mut buf = vec![0u8; (width * height * 4) as usize];
    for px in buf.chunks_exact_mut(4) {
        px[3] = 255;
    }
    buf
}

#[cfg(test)]
#[path = "viewport/tests.rs"]
mod tests;
