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

#[path = "viewport/assets.rs"]
#[doc(hidden)]
pub(crate) mod assets;
#[path = "viewport/box_select.rs"]
#[doc(hidden)]
pub(crate) mod box_select;
#[path = "viewport/camera.rs"]
#[doc(hidden)]
pub mod camera;
#[path = "viewport/camera_effects.rs"]
#[doc(hidden)]
pub(crate) mod camera_effects;
#[path = "viewport/convergence.rs"]
#[doc(hidden)]
pub(crate) mod convergence;
#[path = "viewport/display.rs"]
#[doc(hidden)]
pub(crate) mod display;
#[path = "viewport/drawing.rs"]
#[doc(hidden)]
pub mod drawing;
#[path = "viewport/error.rs"]
pub mod error;
pub use error::{RuntimeSnapshotError, ViewportError};
#[doc(hidden)]
pub(crate) mod extension_context;
#[path = "viewport/extension_gizmos.rs"]
#[doc(hidden)]
pub(crate) mod extension_gizmos;
#[path = "viewport/frame_slots.rs"]
#[doc(hidden)]
pub(crate) mod frame_slots;
#[path = "viewport/gizmo.rs"]
#[doc(hidden)]
pub(crate) mod gizmo;
#[path = "viewport/gizmo2d.rs"]
#[doc(hidden)]
pub mod gizmo2d;
#[path = "viewport/gizmo_anchor.rs"]
#[doc(hidden)]
pub(crate) mod gizmo_anchor;
#[path = "viewport/gizmo_drag.rs"]
#[doc(hidden)]
pub(crate) mod gizmo_drag;
#[path = "viewport/gizmo_icons.rs"]
#[doc(hidden)]
pub(crate) mod gizmo_icons;
#[path = "viewport/guides.rs"]
#[doc(hidden)]
pub(crate) mod guides;
#[path = "viewport/guides2d.rs"]
#[doc(hidden)]
pub(crate) mod guides2d;
#[path = "viewport/guides3d.rs"]
#[doc(hidden)]
pub(crate) mod guides3d;
#[cfg(any(test, feature = "test-control"))]
#[path = "viewport/inspection.rs"]
#[doc(hidden)]
pub mod inspection;
#[path = "viewport/interaction.rs"]
#[doc(hidden)]
pub(crate) mod interaction;
#[path = "viewport/light_handles.rs"]
#[doc(hidden)]
pub(crate) mod light_handles;
#[path = "viewport/moves.rs"]
mod moves;
#[path = "viewport/navigation.rs"]
#[doc(hidden)]
pub(crate) mod navigation;
#[path = "viewport/orientation.rs"]
#[doc(hidden)]
pub(crate) mod orientation;
#[path = "viewport/picking2d.rs"]
#[doc(hidden)]
pub(crate) mod picking2d;
#[path = "viewport/picking3d.rs"]
#[doc(hidden)]
pub mod picking3d;
#[path = "viewport/presentation.rs"]
#[doc(hidden)]
pub(crate) mod presentation;
#[path = "viewport/preview_markers.rs"]
#[doc(hidden)]
pub(crate) mod preview_markers;
#[path = "viewport/profiler.rs"]
#[doc(hidden)]
pub(crate) mod profiler;
#[path = "viewport/readback.rs"]
#[doc(hidden)]
pub(crate) mod readback;
#[path = "viewport/rendering.rs"]
#[doc(hidden)]
pub(crate) mod rendering;
#[path = "viewport/screen_camera_preview.rs"]
#[doc(hidden)]
pub(crate) mod screen_camera_preview;
#[path = "viewport/selection.rs"]
#[doc(hidden)]
pub(crate) mod selection;
#[path = "viewport/selection_outline.rs"]
#[doc(hidden)]
pub(crate) mod selection_outline;
#[path = "viewport/sizing.rs"]
#[doc(hidden)]
pub(crate) mod sizing;
#[path = "viewport/startup.rs"]
#[doc(hidden)]
pub(crate) mod startup;
#[path = "viewport/surfaces.rs"]
#[doc(hidden)]
pub(crate) mod surfaces;
#[cfg(feature = "test-support")]
#[path = "tests/viewport/mod.rs"]
#[doc(hidden)]
pub mod test_support;
#[path = "viewport/texture_presentation.rs"]
#[doc(hidden)]
pub(crate) mod texture_presentation;
#[path = "viewport/tool_overlay.rs"]
#[doc(hidden)]
pub(crate) mod tool_overlay;
#[path = "viewport/transforms.rs"]
#[doc(hidden)]
pub(crate) mod transforms;
#[path = "viewport/world_hydration.rs"]
#[doc(hidden)]
pub(crate) mod world_hydration;
#[path = "viewport/world_loading.rs"]
#[doc(hidden)]
pub(crate) mod world_loading;
#[path = "viewport/world_view.rs"]
#[doc(hidden)]
pub(crate) mod world_view;

#[cfg(all(test, feature = "test-support"))]
use acacia_ecs::Transform2D;
#[cfg(all(test, feature = "test-support"))]
use drawing::OverlayMarks;
#[cfg(all(test, feature = "test-support"))]
use drawing::restore_rgba_rect;
#[cfg(all(test, feature = "test-support"))]
use readback::contain_rgba_nearest;
#[cfg(all(test, feature = "test-support"))]
use readback::{is_debug_magenta_contaminated, is_debug_magenta_frame, is_transparent_frame};

macro_rules! world_view_visibility {
    ($test_visibility:vis) => {
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;

use acacia_editor_host::world_view::extensions::WorldViewImportStore;
use acacia_editor_host::world_view::view2d::WorldView2d;
use acacia_editor_host::world_view::view3d::WorldView3d;
use acacia_core::{Entity, GizmoPivotMode, GizmoTool, TransformSpace};
#[cfg(feature = "test-support")]
use acacia_core::NodePose3D;
use acacia_gizmos::handles::TransformDrag;
use acacia_gizmos::{GizmoSnapSpec, TransformGizmoPart};
use std::cell::Cell;
#[cfg(any(test, feature = "test-support"))]
use acacia_gpu_test_support::{GpuProbeFailure, GpuProbeFailureClass, gpu_action_or_skip};
use acacia_render::CameraRenderers;
use acacia_render::config::{RenderFeatureDiagnostic, assemble_renderers};
use acacia_render::frame_target::FrameTarget;
pub use camera::EditorCamera;
use camera::RenderSurface;
use readback::PendingViewportReadback;
use screen_camera_preview::ScreenCameraPreviewTarget;
pub use texture_presentation::PublishedFrames;

use acacia_editor_host::viewport_contract::ViewportViewMode;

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
    #[cfg(any(test, feature = "test-control"))]
    probe: Option<inspection::WorldViewProbe>,
    #[doc(hidden)]
    $test_visibility app: acacia_app::App,
    #[doc(hidden)]
    $test_visibility camera: Entity,
    #[doc(hidden)]
    $test_visibility editor_camera: EditorCamera,
    /// The editor's 2D camera, kept by the linked package that draws 2D;
    /// `None` without one.
    view_2d: Option<Box<dyn WorldView2d>>,
    /// The editor camera's 3D side, kept by the linked package that draws
    /// 3D; `None` without one.
    view_3d: Option<Box<dyn WorldView3d>>,
    screen_camera_preview_target: Option<ScreenCameraPreviewTarget>,
    #[doc(hidden)]
    $test_visibility target: FrameTarget,
    #[doc(hidden)]
    $test_visibility width: u32,
    #[doc(hidden)]
    $test_visibility height: u32,
    #[doc(hidden)]
    $test_visibility gpu_state: ViewportGpuState,
    /// Entities spawned by the most recent world load, despawned on the next
    /// `reload_world` so the viewport never accumulates stale geometry. The
    /// persistent editor camera (spawned in `new`) is never in this set.
    #[doc(hidden)]
    $test_visibility world_entities: Vec<Entity>,
    /// Maps each spawned world node back to its authoring node id, so a
    /// left-click pick (`pick_node_at`) resolves to the id `Session.Selection.Set`
    /// expects. Rebuilt on every `set_world`/`reload_world`.
    #[doc(hidden)]
    $test_visibility entity_to_node: HashMap<Entity, String>,
    /// The runtime nodes play snapshots named that the current world load
    /// could not show, each reported once rather than on every snapshot.
    skipped_runtime_nodes: HashSet<uuid::Uuid>,
    /// The frame a package draws in place of the plain update, if any.
    frame_override: Option<Box<dyn acacia_editor_host::world_view::FrameOverride>>,
    /// One immutable project-import generation and its exact target. The
    /// snapshot is refreshed at the start of each hydration operation and
    /// shared by every callback in that operation.
    import_store: Option<WorldViewImportStore>,
    /// The project root directory used to resolve authored node instances.
    project_root: Option<PathBuf>,
    /// Active manipulation tool; selects translate / rotate / scale on drag.
    gizmo_tool: GizmoTool,
    /// Whether the transform gizmo is shown + grabbable. False in the toolbar's
    /// Select tool, where a click only picks (no manipulation handles).
    #[doc(hidden)]
    $test_visibility gizmo_visible: bool,
    /// Coordinate space for transform gizmo axes (`Global` vs `Local`).
    gizmo_space: TransformSpace,
    /// Pivot mode for transform gizmos (`Pivot` vs `Center`).
    gizmo_pivot: GizmoPivotMode,
    /// Snap specification active during gizmo drags.
    gizmo_snap: GizmoSnapSpec,
    /// Snap 2D World View drags to `1 / PPU` art-pixel boundaries.
    pixel_snap_2d: bool,
    /// Gizmo handle part currently hovered by the pointer.
    gizmo_hovered: TransformGizmoPart,
    /// Gizmo handle part currently pressed/dragged.
    gizmo_active: TransformGizmoPart,
    /// The selected node ids, mirrored from the host in selection order. The
    /// last is the active node, whose world transform the gizmo follows; an
    /// empty selection hides the gizmo.
    selection: Vec<String>,
    /// Where the pointer rests over the view, in buffer pixels; `None` while
    /// it is away or the camera moves. The node under it is outlined.
    hover_point: Option<(f32, f32)>,
    /// The turn toward an axis that a click on the orientation widget
    /// started, while it runs.
    view_turn: Option<orientation::ViewTurn>,
    /// The in-progress gizmo drag and its most recent signed rotation delta angle, if any.
    gizmo_drag: Option<(TransformDrag, Cell<f32>)>,
    /// The drag of the gizmo at an extension's anchor, while one runs.
    anchor_drag: Option<gizmo_anchor::AnchorDrag>,
    /// The grabbed handle of the active node's light, if any.
    light_drag: Option<light_handles::LightHandleDrag>,
    /// The box selection marquee, in buffer pixels, if one is dragged.
    marquee: Option<acacia_core::Rect>,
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
    #[doc(hidden)]
    $test_visibility poisoned: bool,
    convergence_assets_pending: bool,
    follow_game_camera_effects: bool,
    /// Last completed explicit capture frame. Live presentation does not use
    /// this buffer.
    #[doc(hidden)]
    $test_visibility last_frame: Vec<u8>,
    pending_readback: Option<PendingViewportReadback>,
    #[doc(hidden)]
    $test_visibility completed_readbacks: u64,
    pipeline_frame_pending: bool,
    painted_overlay: presentation::PaintedOverlay,
    /// The shapes edit-mode gizmo drawers drew for the current world.
    extension_gizmos: Vec<acacia_editor_protocol::viewport::GizmoShape>,
    /// The shapes the active editor tool drew for the next frames.
    tool_shapes: Vec<acacia_editor_protocol::viewport::ToolShape>,
    /// The declarative handles and visual state the active editor tool emitted.
    tool_handles: Vec<acacia_editor_protocol::viewport::ToolHandle>,
    tool_handle_visual: acacia_editor_host::world_view::ToolHandleOverlayVisual,
    /// The imported meshes tools drew, read on first use; `None` when the
    /// import store has none under that id.
    tool_meshes: HashMap<acacia_core::AssetId, Option<tool_overlay::ToolMesh>>,
    /// Made on the first frame presented as a texture.
    presentation: Option<texture_presentation::TexturePresentation>,
    /// The exchange of the frame shown, which the UI holds.
    published: PublishedFrames,
    /// The slot textures made for the rings Play presents into.
    exported_slots: frame_slots::ExportedSlots,
    scale_factor: f64,
    current_surface: RenderSurface,
    /// The `acacia-id` of the element highlighted in the UI-document Asset
    /// Preview, mirrored from the Asset Structure selection. `None` clears the
    /// highlight. Only ever set on the asset-preview renderer; the world
    /// viewport leaves it `None`, so its worlds are never touched.
    extensions: Vec<Box<dyn acacia_editor_host::world_view::extensions::WorldViewExtension>>,
}

#[cfg(any(test, feature = "test-support"))]
impl ViewportRenderer {
    pub fn app_mut(&mut self) -> &mut acacia_app::App {
        &mut self.app
    }

    pub fn target_texture(&self) -> acacia_gpu::GpuTextureId {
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
    /// Assemble this viewport's camera renderers from what its app
    /// registered and `manifest`, through the assembly a player runs at
    /// boot, so the scene view and the Game View draw with the renderers a
    /// built player draws with. Returns each feature a renderer draws
    /// without.
    pub fn apply_authored_renderer(
        &mut self,
        manifest: &acacia_loader::RendererManifest,
    ) -> Result<Vec<RenderFeatureDiagnostic>, ViewportError> {
        let diagnostics = assemble_renderers(&mut self.app.world, manifest)
            .map_err(|source| ViewportError::ApplyAuthoredPipeline(Box::new(source)))?;
        self.invalidate_convergence();
        Ok(diagnostics)
    }

    /// Assemble the renderers the packages registered, before the first frame
    /// of a view that no project's renderers were applied to: a preview, a
    /// view without a project, or one whose project is not imported yet.
    fn assemble_missing_renderers(&mut self) -> Result<(), ViewportError> {
        let assembled = self
            .app
            .world
            .get_resource::<CameraRenderers>()
            .is_some_and(|renderers| renderers.is_assembled());
        if assembled {
            return Ok(());
        }
        for dropped in self.apply_authored_renderer(&acacia_loader::RendererManifest::default())? {
            tracing::warn!(target: "viewport", "default renderer: {dropped}");
        }
        Ok(())
    }

    /// Install a custom render pipeline host callback (Rust or managed C#) so
    /// editor viewport and Game View frames render through its overridden `Render`.
    pub fn install_render_pipeline_host(
        &mut self,
        callback: std::sync::Arc<dyn acacia_render::RenderPipelineCallback>,
    ) {
        acacia_render::install_render_pipeline_host(&mut self.app.world, callback);
        self.invalidate_convergence();
    }

    /// Install a Rust [`acacia_render::AcaciaRenderPipeline`] override on this view.
    pub fn install_render_pipeline<P: acacia_render::AcaciaRenderPipeline>(&mut self, pipeline: P) {
        acacia_render::install_render_pipeline(&mut self.app.world, pipeline);
        self.invalidate_convergence();
    }

    /// Remove any installed custom render pipeline override so this view renders
    /// with the default camera loop.
    pub fn clear_render_pipeline_host(&mut self) {
        acacia_render::clear_render_pipeline_host(&mut self.app.world);
        self.invalidate_convergence();
    }

    /// Drain diagnostics recorded when a custom render pipeline's overridden `Render`
    /// failed and this view fell back to default camera rendering.
    pub fn take_render_pipeline_diagnostics(&mut self) -> Vec<String> {
        self.app
            .world
            .get_resource_mut::<acacia_render::RenderPipelineDiagnostics>()
            .map(|mut diagnostics| diagnostics.take().into_iter().map(|entry| entry.to_string()).collect())
            .unwrap_or_default()
    }
}
    };
}

#[cfg(feature = "test-support")]
world_view_visibility!(pub);
#[cfg(not(feature = "test-support"))]
world_view_visibility!(pub(crate));
