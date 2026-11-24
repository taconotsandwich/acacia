//! Live engine render driver for the editor viewport.
//!
//! Builds a windowless `acacia` `App` with the shell's world-view plugin set,
//! loads the editor's current node file into it, and
//! renders it from an interactive editor camera to an offscreen `FrameTarget`.
//! The renderer shares the editor UI's device, so it can publish frames as
//! textures the UI samples. Explicit captures cross to the CPU through one
//! asynchronous GPU-to-CPU readback. At most one readback is in flight, and
//! device loss freezes the last completed frame instead of fabricating a
//! replacement.
//!
//! Geometry is loaded only from real node data and the project's import store.
//! Missing meshes stay missing; the viewport reports that state instead of
//! drawing stand-ins that could be mistaken for authored content.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

#[path = "viewport/assets.rs"]
mod assets;
#[path = "viewport/camera.rs"]
mod camera;
#[path = "viewport/camera_effects.rs"]
mod camera_effects;
#[path = "viewport/convergence.rs"]
mod convergence;
#[path = "viewport/display.rs"]
mod display;
#[path = "viewport/drawing.rs"]
mod drawing;
#[path = "viewport/extension_gizmos.rs"]
mod extension_gizmos;
#[path = "viewport/frame_slots.rs"]
mod frame_slots;
#[path = "viewport/gizmo.rs"]
mod gizmo;
#[cfg(feature = "editor-package-acacia-rendering2d")]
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
mod lighting;
#[path = "viewport/navigation.rs"]
mod navigation;
#[path = "viewport/navigation_overlay.rs"]
mod navigation_overlay;
#[cfg(feature = "editor-package-acacia-rendering2d")]
#[path = "viewport/picking2d.rs"]
mod picking2d;
#[cfg(feature = "editor-package-acacia-rendering2d")]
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
#[cfg(all(
    feature = "editor-package-acacia-animation3d",
    feature = "editor-package-acacia-editor"
))]
#[path = "viewport/skeleton_preview.rs"]
mod skeleton_preview;
#[path = "viewport/startup.rs"]
mod startup;
#[path = "viewport/surfaces.rs"]
mod surfaces;
#[path = "viewport/texture_presentation.rs"]
mod texture_presentation;
#[path = "viewport/tool_overlay.rs"]
mod tool_overlay;
#[path = "viewport/transforms.rs"]
mod transforms;
#[cfg(all(
    any(test, feature = "test-support"),
    feature = "editor-package-acacia-ui"
))]
#[path = "tests/viewport/ui_debug/mod.rs"]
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
#[cfg(any(test, feature = "test-support"))]
use acacia_gpu_test_support::{GpuProbeFailure, GpuProbeFailureClass, gpu_action_or_skip};
#[cfg(test)]
use acacia_node::{TransformData2D, TransformData3D};
use acacia_render::config::{PipelineConfig, apply_authored_pipeline};
use acacia_render::frame_target::FrameTarget;
#[cfg(test)]
use acacia_window::{WindowState, Windows};
pub use camera::EditorCamera;
use camera::RenderSurface;
#[cfg(all(test, feature = "editor-package-acacia-ui"))]
use drawing::OverlayMarks;
#[cfg(all(test, feature = "editor-package-acacia-rendering2d"))]
use drawing::draw_editor_2d_grid;
#[cfg(test)]
use drawing::restore_rgba_rect;
use gizmo_drag::GizmoDrag;
use glam::Vec2;
#[cfg(test)]
use picking3d::ray_aabb;
#[cfg(test)]
use picking3d::{camera_ray_through_pixel, ray_aabb_world};
use readback::PendingViewportReadback;
#[cfg(test)]
use readback::contain_rgba_nearest;
#[cfg(any(test, feature = "test-support"))]
pub use readback::opaque_black;
#[cfg(test)]
use readback::{is_debug_magenta_contaminated, is_debug_magenta_frame, is_transparent_frame};
use screen_camera_preview::ScreenCameraPreviewTarget;

#[cfg(test)]
use crate::viewport_contract::TransformValues;
use crate::viewport_contract::ViewportViewMode;

#[cfg(any(test, feature = "test-support"))]
pub(super) fn gpu_readiness(ready: bool) -> Result<(), GpuProbeFailure> {
    ready.then_some(()).ok_or_else(|| {
        GpuProbeFailure::new(
            GpuProbeFailureClass::AdapterUnavailable,
            "editor viewport renderer has no GPU adapter",
        )
    })
}

#[cfg(any(test, feature = "test-support"))]
pub fn gpu_ready_or_skip(ready: bool) -> bool {
    gpu_action_or_skip(gpu_readiness(ready)).is_some()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewportGpuState {
    Unavailable,
    Ready,
    Lost,
}

pub struct ViewportRenderer {
    pub(crate) app: acacia_app::App,
    camera: Entity,
    #[cfg(feature = "editor-package-acacia-rendering2d")]
    editor_camera_2d: Entity,
    editor_camera: EditorCamera,
    editor_camera_2d_position: Vec2,
    editor_camera_2d_world_height: Option<f32>,
    screen_camera_preview_target: Option<ScreenCameraPreviewTarget>,
    pub(crate) target: FrameTarget,
    width: u32,
    height: u32,
    pub(crate) gpu_state: ViewportGpuState,
    /// Entities spawned by the most recent world load, despawned on the next
    /// `reload_world` so the viewport never accumulates stale geometry. The
    /// persistent editor camera (spawned in `new`) is never in this set.
    world_entities: Vec<Entity>,
    /// Maps each spawned world node back to its authoring node id, so a
    /// left-click pick (`pick_node_at`) resolves to the id `World.Selection.Set`
    /// expects. Rebuilt on every `set_world`/`reload_world`.
    pub(crate) entity_to_node: HashMap<Entity, String>,
    /// The runtime nodes play snapshots named that the current world load
    /// could not show, each reported once rather than on every snapshot.
    skipped_runtime_nodes: HashSet<uuid::Uuid>,
    #[cfg(feature = "editor-package-acacia-tweening")]
    pub(crate) tween_preview: Option<crate::tween_preview::TweenFramePreview>,
    /// One immutable project-import generation and its exact target. The
    /// snapshot is refreshed at the start of each hydration operation and
    /// shared by every callback in that operation.
    import_store: Option<ViewportImportStore>,
    /// The project root directory used to resolve authored node instances.
    project_root: Option<PathBuf>,
    /// The three persistent gizmo axis-handle entities (X, Y, Z), spawned once in
    /// `new` and kept out of `world_entities` so they survive `reload_world` like
    /// the editor camera. Hidden (MeshRenderer3D disabled) until a node is selected.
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
    convergence_assets_pending: bool,
    follow_game_camera_effects: bool,
    followed_camera_effects: Option<camera_effects::FollowedCameraEffects>,
    /// Last completed explicit capture frame. Live presentation does not use
    /// this buffer.
    pub(crate) last_frame: Vec<u8>,
    pending_readback: Option<PendingViewportReadback>,
    completed_readbacks: u64,
    pipeline_frame_pending: bool,
    painted_overlay: presentation::PaintedOverlay,
    /// The segments and points edit-mode gizmo drawers drew for the current
    /// world.
    extension_gizmos: Vec<crate::viewport_contract::GizmoLine>,
    extension_gizmo_points: Vec<crate::viewport_contract::GizmoPoint>,
    /// The shapes the active editor tool drew for the next frames.
    tool_shapes: Vec<crate::viewport_contract::ToolShape>,
    /// The imported meshes tools drew, read on first use; `None` when the
    /// import store has none under that id.
    tool_meshes: HashMap<acacia_core::AssetId, Option<tool_overlay::ToolMesh>>,
    /// Made on the first frame presented as a texture.
    presentation: Option<texture_presentation::TexturePresentation>,
    scale_factor: f64,
    current_surface: RenderSurface,
    /// The `data-acacia-id` of the element highlighted in the UI-document Asset
    /// Preview, mirrored from the Asset Structure selection. `None` clears the
    /// highlight. Only ever set on the asset-preview renderer; the world
    /// viewport leaves it `None`, so its worlds are never touched.
    #[cfg(feature = "editor-package-acacia-ui")]
    ui_selection_highlight_id: Option<String>,
}

#[cfg(any(test, feature = "test-support"))]
impl ViewportRenderer {
    pub fn app_mut(&mut self) -> &mut acacia_app::App {
        &mut self.app
    }

    pub fn target_texture(&self) -> acacia_gpu::TextureHandle {
        self.target.texture
    }

    pub fn gpu_state(&self) -> ViewportGpuState {
        self.gpu_state
    }

    pub fn last_frame(&self) -> &[u8] {
        &self.last_frame
    }

    pub fn last_frame_mut(&mut self) -> &mut Vec<u8> {
        &mut self.last_frame
    }
}

impl ViewportRenderer {
    /// Merge a compiled authored renderer into this viewport's live render
    /// pipeline through the shared constructor-registry apply path, giving the
    /// scene view and the Game View the same authored-renderer treatment built
    /// players apply at boot. Additive: the editor-only routing the app
    /// installs is preserved. Returns the merge's message for each feature the
    /// renderer turns on that its rendering path draws without.
    pub fn apply_authored_renderer(
        &mut self,
        config: &PipelineConfig,
    ) -> Result<Vec<String>, String> {
        #[cfg(feature = "editor-package-acacia-rendering2d")]
        let direct = crate::viewport_world::prepare_scene_renderer(&self.app.world, config)?;
        let dropped = apply_authored_pipeline(&mut self.app.world, config)?;
        #[cfg(feature = "editor-package-acacia-rendering2d")]
        if let Some(pipeline) = direct {
            self.app
                .world
                .resource_mut::<acacia_render::CameraRenderers>()
                .insert_kind(acacia_render::CameraSourceKind::Camera2D, pipeline);
        }
        #[cfg(feature = "editor-package-acacia-rendering2d")]
        acacia_render2d::apply_sort_settings(&mut self.app.world, config);
        self.invalidate_convergence();
        Ok(dropped)
    }
}

#[derive(Clone)]
struct ViewportImportStore {
    project_root: PathBuf,
    store: Arc<acacia_asset::ProjectImportStore>,
    target: ImportTarget,
}

#[cfg(all(test, feature = "editor-package-acacia-navigation3d"))]
#[path = "tests/viewport/navigation_overlay_tests/mod.rs"]
mod navigation_overlay_tests;
#[cfg(test)]
#[path = "tests/viewport/mod.rs"]
mod tests;
