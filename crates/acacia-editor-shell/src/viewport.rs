//! Live engine render driver for the editor viewport.
//!
//! Builds a windowless `acacia` `App` with the shell's world-view plugin set,
//! loads the editor's current node file into it, and
//! renders it from an interactive editor camera to an offscreen `FrameTarget`.
//! Live frames are imported into Slint from the shared wgpu device. CPU readback
//! remains available only for explicit captures, smoke tests, and thumbnails.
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
#[cfg(feature = "editor-package-acacia-render2d")]
#[path = "viewport/gizmo_2d.rs"]
mod gizmo_2d;
#[path = "viewport/gizmo_drag.rs"]
mod gizmo_drag;
#[path = "viewport/grid.rs"]
mod grid;
#[path = "viewport/guides.rs"]
mod guides;
#[path = "viewport/guides2d.rs"]
mod guides2d;
#[path = "viewport/guides3d.rs"]
mod guides3d;
#[path = "viewport/interaction.rs"]
mod interaction;
#[path = "viewport/navigation.rs"]
mod navigation;
#[path = "viewport/navigation_overlay.rs"]
mod navigation_overlay;
#[cfg(feature = "editor-package-acacia-render2d")]
#[path = "viewport/picking2d.rs"]
mod picking2d;
#[cfg(feature = "editor-package-acacia-render2d")]
#[path = "viewport/picking2d_geometry.rs"]
mod picking2d_geometry;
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
#[cfg(feature = "editor-package-acacia-ui")]
#[path = "viewport/ui_hit_test.rs"]
mod ui_hit_test;
#[cfg(feature = "editor-package-acacia-ui")]
#[path = "viewport/ui_selection_highlight.rs"]
mod ui_selection_highlight;
#[path = "viewport/world_hydration.rs"]
mod world_hydration;
#[path = "viewport/world_loading.rs"]
mod world_loading;

use acacia_asset::ImportTarget;
use acacia_core::Entity;
#[cfg(test)]
use acacia_ecs::LocalTransform2D;
#[cfg(test)]
use acacia_editor::play::PlayUiCanvasSnapshot;
#[cfg(test)]
use acacia_gizmos::GizmoAxis;
use acacia_gizmos::GizmoTool;
#[cfg(test)]
use acacia_node::{Transform2DData, Transform3DData};
use acacia_render::config::{apply_authored_pipeline, PipelineConfig};
use acacia_render::frame_target::FrameTarget;
#[cfg(test)]
use acacia_window::{WindowState, Windows};
pub use camera::EditorCamera;
use camera::RenderSurface;
#[cfg(all(test, feature = "editor-package-acacia-render2d"))]
use drawing::draw_editor_2d_grid;
#[cfg(all(test, feature = "editor-package-acacia-ui"))]
use drawing::draw_screen_rect;
#[cfg(test)]
use drawing::restore_rgba_rect;
use gizmo_drag::GizmoDrag;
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

#[cfg(test)]
use crate::viewport_contract::TransformValues;
use crate::viewport_contract::ViewportViewMode;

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
    /// The project's import cache root and exact target, set by the shell once
    /// the project is known. When absent, imported asset references remain
    /// unresolved.
    import_cache: Option<ViewportImportCache>,
    /// The project root directory, set by the shell alongside `import_cache`.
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
    navigation_overlay_visible: bool,
    /// Console command registry (builtins + node commands). Held as a sibling of
    /// `app` so `execute_command` can pass `&mut app.world` without aliasing a
    /// world resource. Commands target the edit-time preview world.
    command_registry: acacia_console::CommandRegistry,
    /// Set once a tick panics: the world is left mid-unwind, so further updates
    /// are skipped (the viewport freezes on a blank frame) rather than re-ticking
    /// a corrupted `App`.
    poisoned: bool,
    /// Last completed explicit capture frame. Live presentation does not use
    /// this buffer.
    last_frame: Vec<u8>,
    pending_readback: Option<PendingViewportReadback>,
    completed_readbacks: u64,
    scale_factor: f64,
    current_surface: RenderSurface,
    /// The `data-acacia-id` of the element highlighted in the UI-document Asset
    /// Preview, mirrored from the Asset Structure selection. `None` clears the
    /// highlight. Only ever set on the asset-preview renderer; the world
    /// viewport leaves it `None`, so its worlds are never touched.
    #[cfg(feature = "editor-package-acacia-ui")]
    ui_selection_highlight_id: Option<String>,
}

impl ViewportRenderer {
    /// Merge a compiled authored renderer into this viewport's live render
    /// pipeline through the shared constructor-registry apply path, giving the
    /// Game View the same authored-renderer treatment built players apply at
    /// boot. Additive: the editor-only routing the app installs is preserved.
    pub fn apply_authored_renderer(&mut self, config: &PipelineConfig) -> Result<(), String> {
        apply_authored_pipeline(&mut self.app.world, config)
    }
}

#[derive(Clone)]
struct ViewportImportCache {
    root: PathBuf,
    target: ImportTarget,
}

#[cfg(all(test, feature = "editor-package-acacia-navigation3d"))]
#[path = "viewport/navigation_overlay_tests.rs"]
mod navigation_overlay_tests;
#[cfg(test)]
#[path = "viewport/presentation_tests.rs"]
mod presentation_tests;
#[cfg(test)]
#[path = "viewport/tests/mod.rs"]
mod tests;
