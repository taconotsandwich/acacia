//! The World View: the renderer behind the Viewport, the Asset Preview, the
//! Game View and the model thumbnails. The render coordinator schedules it;
//! the editor's composition root links one in, or none.

use std::sync::Arc;

use acacia_core::{AssetId, Entity, GizmoPivotMode, GizmoTool, NodePose3D, Rect, TransformSpace};
use acacia_editor::play::PlayUICanvasSnapshot;
use acacia_editor::play::frame_ring::FrameRing;
use acacia_editor::session::FrameSlotExporter;
use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_node::{NodeData, NodeFile};
use acacia_profiler::ProfilerSnapshot;
use glam::Vec3;

use crate::render_coordinator::VisibleRenderers;
use crate::viewport_contract::{ImportedAssetRefresh, Presentation, ViewportDebugStats, ViewportViewMode};
use acacia_editor_protocol::viewport::{GizmoShape, SnapSettings, ToolHandle, ToolShape, ToolView};
use acacia_gizmos::{GizmoCameraView, TransformGizmoPart};
use light_handles::LightEdit;

pub mod canonicalize;
#[cfg(any(test, feature = "test-support"))]
pub mod contribution_view;
mod error;
pub mod extensions;
pub mod factory;
pub mod geometry;
pub mod light_handles;
pub mod plugins;
pub mod stages;
mod unavailable;
pub mod view2d;
pub mod view3d;

pub use error::WorldViewError;

/// One surface of the World View, as the editor host drives it.
pub trait WorldView {
    fn set_project_import_store(
        &mut self,
        project_root: std::path::PathBuf,
        target: acacia_asset::ImportTarget,
    ) -> Result<(), acacia_asset::AssetRegistryError>;
    fn set_project_root(&mut self, project_root: std::path::PathBuf);
    fn apply_renderer_configuration(
        &mut self,
        configuration: &dyn WorldViewConfiguration,
    ) -> Result<Vec<String>, WorldViewError>;
    fn apply_runtime_snapshot(
        &mut self,
        live: &[NodeData],
        ui_snapshots: &[PlayUICanvasSnapshot],
    ) -> Result<(), WorldViewError>;
    fn capture_frame(
        &mut self,
        surface: ViewportSurfaceKind,
        timeout: std::time::Duration,
    ) -> Result<Vec<u8>, WorldViewError>;
    /// Drop the frame override, if there is one; whether there was.
    fn clear_frame_override(&mut self) -> bool;
    fn clear_screen_camera_preview_target(&mut self) -> bool;
    /// Whether the view draws 3D worlds, which the 3D previews need.
    fn draws_3d(&self) -> bool;
    fn drop_position_at(&self, x: f32, y: f32) -> [f32; 3];
    fn end_gizmo_drag(&mut self);
    fn execute_command(&mut self, input: &str) -> acacia_console::CommandResult;
    fn export_trace(&self) -> String;
    fn fly_view(&mut self, dir: Vec3, dt: f32);
    fn follows_game_camera_effects(&self) -> bool;
    fn frame_node(&mut self, node_id: &str) -> bool;
    fn frame_node_bounds(&mut self, node_id: &str, center: Vec3, extents: Vec3) -> bool;
    fn frame_origin(&mut self);
    fn frame_selected(&mut self) -> bool;
    fn frame_slot_exporter(&self) -> Option<Arc<dyn FrameSlotExporter>>;
    fn gizmo_drag_to(&self, x: f64, y: f64) -> Option<NodePose3D>;
    fn gpu_ready(&self) -> bool;
    fn has_pending_readback(&self) -> bool;
    fn height(&self) -> u32;
    fn loaded_world_bounds(&self) -> Option<([f32; 3], [f32; 3])>;
    fn look_view(&mut self, dx: f32, dy: f32);
    fn navigation_overlay_visible(&self) -> bool;
    fn needs_more_frames(&self) -> bool;
    fn orbit_view(&mut self, dx: f32, dy: f32);
    fn pan_view(&mut self, dx: f32, dy: f32);
    fn pick_node_at(&self, x: f32, y: f32) -> Option<String>;
    /// Whether frames are due without a request: pipelines still compile,
    /// or the view still turns toward an axis.
    fn pipelines_need_frame(&self) -> bool;
    fn poll_pending_frame(&mut self) -> Option<Vec<u8>>;
    fn present(&mut self, surface: ViewportSurfaceKind) -> Presentation;
    /// Show the newest frame Play presented into `ring`, from the textures
    /// the view's [`Self::frame_slot_exporter`] made when the ring keeps its
    /// frames on the GPU.
    fn present_ring_frame(&mut self, ring: &FrameRing) -> Presentation;
    fn profiler_snapshot(&self, selected: Option<u64>) -> ProfilerSnapshot;
    fn profiling_enabled(&self) -> bool;
    /// The world ray (origin, unit direction) under render-buffer pixel
    /// `(x, y)`.
    fn ray_at(&self, x: f32, y: f32) -> ([f32; 3], [f32; 3]);
    fn read_presented_frame(&self) -> Result<(Vec<u8>, u32, u32), WorldViewError>;
    fn refresh_imported_assets(
        &mut self,
        changed: &[AssetId],
        removed: &[AssetId],
    ) -> Result<ImportedAssetRefresh, WorldViewError>;
    /// Show the loaded world with `nodes`, some of those it was loaded from,
    /// with the names, active states, transforms and component values given
    /// here, as a reload of the world with them would. The components a node
    /// does not name keep their values; its marker for an inactive node always
    /// counts. False when only a reload can show them; the caller then
    /// reloads the world.
    fn edit_nodes(&mut self, nodes: &[NodeData]) -> bool;
    fn reload_runtime_world(&mut self, world: &NodeFile) -> Result<(), WorldViewError>;
    /// The loads of imported outputs the view failed to decode since the
    /// last call, for the editor to import them again from source.
    fn take_failed_loads(&mut self) -> Vec<acacia_asset::FailedLoad>;
    /// Diagnostics recorded when a custom render pipeline's overridden `Render`
    /// failed and the view fell back to default camera rendering.
    fn take_render_pipeline_diagnostics(&mut self) -> Vec<String> {
        Vec::new()
    }
    fn reload_world(&mut self, world: &NodeFile) -> Result<(), WorldViewError>;
    fn render_runtime(&mut self) -> Vec<u8>;
    fn resize(&mut self, width: u32, height: u32);
    fn resize_display(&mut self, width: u32, height: u32, scale_factor: f64);
    fn runtime_camera_status(&self) -> String;
    fn scale_factor(&self) -> f64;
    fn screen_point(&self, world: [f32; 3]) -> Option<[i32; 2]>;
    /// The selected node ids in selection order, the active node last.
    fn selection(&self) -> &[String];
    /// Show the view's extensions the snapshot the host published, which
    /// carries the package views they draw from.
    fn sync_snapshot(&mut self, snapshot: &acacia_editor::state::EditorPanelSnapshot);
    /// Offer a primary-button pointer event at a render-buffer pixel to the
    /// view's extensions, before the gizmo and picking.
    fn extension_pointer(&mut self, pointer: extensions::WorldViewPointer) -> extensions::WorldViewPointerOutcome;
    fn set_extension_gizmos(&mut self, shapes: Vec<GizmoShape>);
    fn set_follow_game_camera_effects(&mut self, enabled: bool);
    /// Draw every frame through `frame` in place of a plain update, until
    /// cleared or until it fails.
    fn set_frame_override(&mut self, frame: Box<dyn FrameOverride>);
    fn set_gizmo_pivot(&mut self, pivot: GizmoPivotMode);
    fn set_gizmo_tool(&mut self, tool: GizmoTool);
    fn set_gizmo_visible(&mut self, visible: bool);
    fn set_snap_settings(&mut self, snap: SnapSettings);
    fn set_transform_space(&mut self, space: TransformSpace);
    /// Rest the pointer at `(x, y)`: hover the gizmo part there, and outline
    /// the node under it in the next frame. Returns whether a frame is due.
    fn hover_gizmo(&mut self, x: f64, y: f64) -> bool;
    fn set_navigation_overlay_visible(&mut self, visible: bool);
    fn set_profiling_enabled(&mut self, on: bool);
    fn set_screen_camera_preview_target(&mut self, width: u32, height: u32, scale_factor: f64) -> bool;
    /// Mirror the host's selection, in selection order: the view outlines
    /// every node, and the transform gizmo follows the last, the active node,
    /// by the gizmo pivot mode. An empty selection hides the gizmo.
    fn set_selection(&mut self, nodes: &[String]);
    fn set_tool_shapes(&mut self, shapes: Vec<ToolShape>);
    fn set_tool_handles(&mut self, handles: Vec<ToolHandle>, visual: ToolHandleOverlayVisual);
    fn tool_camera_view(&self) -> GizmoCameraView;
    fn pixel_snap_2d_step(&self, enabled: bool) -> Option<f32> {
        let _ = enabled;
        None
    }
    fn set_ui_selection_highlight(&mut self, acacia_id: Option<String>);
    fn set_view_mode(&mut self, mode: ViewportViewMode);
    /// Stand `markers` in the world the view shows, framing their bounds
    /// when `frame` is set.
    fn show_preview_markers(&mut self, markers: &acacia_editor::package::PreviewMarkers, frame: bool);
    fn shows_ring_frame(&self, ring: &FrameRing) -> bool;
    fn startup_stats(&self) -> ViewportDebugStats;
    fn tool_view(&self) -> ToolView;
    fn trim_presentation(&mut self);
    fn try_begin_gizmo_drag(&mut self, x: f64, y: f64, start: NodePose3D) -> bool;
    fn ui_document_element_at_normalized(&self, normalized: [f32; 2]) -> Option<String>;
    fn view_mode(&self) -> ViewportViewMode;
    fn width(&self) -> u32;
    /// The world the view shows, which package code reads and marks; `None`
    /// for a view that keeps no world.
    fn world(&self) -> Option<&acacia_ecs::World>;
    fn world_mut(&mut self) -> Option<&mut acacia_ecs::World>;
    /// The authoring node `entity` of the shown world was loaded from.
    fn entity_node(&self, entity: Entity) -> Option<&str>;
    /// The entity of the shown world authoring node `node` was loaded as.
    fn node_entity(&self, node: &str) -> Option<Entity>;
    fn zoom_view(&mut self, delta: f32);
    /// The extension gizmo shapes kept for the next frame.
    fn extension_gizmos(&self) -> &[GizmoShape];
    fn debug_stats(&self) -> ViewportDebugStats;
    /// Turn the view to look down `axis` at its pivot, from the side `axis`
    /// points to, or down the opposite axis when the view already faces
    /// `axis`. The projection stays as it is.
    fn align_view(&mut self, axis: ViewAxis);
    /// The part of the view's orientation widget at buffer pixel `(x, y)`,
    /// or `None` off it. The widget takes the pointer before the transform
    /// gizmo.
    fn orientation_at(&self, x: f64, y: f64) -> Option<OrientationHit>;
    /// Treat the view's device as lost when `device_lost` is set, as a lost GPU
    /// is; whether the view lost one.
    fn apply_device_loss(&mut self, device_lost: bool) -> bool;
    /// Grab the handle of the active node's light at buffer pixel `(x, y)`:
    /// the field it drags, at its value. `None` off every handle. The light
    /// handles take the pointer after the orientation widget and before the
    /// transform gizmo.
    fn begin_light_drag(&mut self, x: f64, y: f64) -> Option<LightEdit>;
    /// Drag the grabbed light handle to buffer pixel `(x, y)`, previewing the
    /// field in the shown world: the field at its new value.
    fn light_drag_to(&mut self, x: f64, y: f64) -> Option<LightEdit>;
    /// Let go of the grabbed light handle, keeping the previewed value or,
    /// unless `keep`, putting the field back: the field as it is left.
    fn end_light_drag(&mut self, keep: bool) -> Option<LightEdit>;
    /// Grab the move gizmo an extension placed at its anchor, when a part of
    /// it is under buffer pixel `(x, y)`: whether it took the press. The
    /// placed gizmo takes the pointer after the light handles and before the
    /// extensions' own pointer and the selected node's gizmo.
    fn begin_anchor_drag(&mut self, x: f64, y: f64) -> bool;
    /// Drag the grabbed anchor gizmo to buffer pixel `(x, y)`: what its
    /// extension made of the move.
    fn anchor_drag_to(&mut self, x: f64, y: f64) -> extensions::WorldViewPointerOutcome;
    /// Let go of the grabbed anchor gizmo where it is or, unless `keep`,
    /// cancel its drag: what its extension made of it.
    fn end_anchor_drag(&mut self, keep: bool) -> extensions::WorldViewPointerOutcome;
    /// The loaded nodes the rectangle `rect`, in buffer pixels, meets: by
    /// their projected framing bounds or their icons. Inactive nodes are
    /// left out.
    fn nodes_in_rect(&self, rect: Rect) -> Vec<String>;
    /// Draw the box selection marquee over `rect`, in buffer pixels, or
    /// none.
    fn set_marquee(&mut self, rect: Option<Rect>);
}

/// Hover, active and drag-guide visual state mirrored to the viewport when drawing declarative tool handles.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct ToolHandleOverlayVisual {
    pub hovered: Option<u64>,
    pub active: Option<u64>,
    pub hovered_part: TransformGizmoPart,
    pub active_part: TransformGizmoPart,
    pub hovered_face: Option<u8>,
    pub active_face: Option<u8>,
    pub drag_start_pose: Option<NodePose3D>,
    pub drag_delta_angle: f32,
}

/// One of the six directions along the world axes a view can look down.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ViewAxis {
    PosX,
    NegX,
    PosY,
    NegY,
    PosZ,
    NegZ,
}

impl ViewAxis {
    /// The axis pointing the other way.
    pub const fn opposite(self) -> Self {
        match self {
            Self::PosX => Self::NegX,
            Self::NegX => Self::PosX,
            Self::PosY => Self::NegY,
            Self::NegY => Self::PosY,
            Self::PosZ => Self::NegZ,
            Self::NegZ => Self::PosZ,
        }
    }
}

/// What the orientation widget holds at a point.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum OrientationHit {
    /// The disc of an axis: a click turns the view down it.
    Axis(ViewAxis),
    /// The widget around the discs: a drag there orbits the view.
    Widget,
}

/// A frame a package draws in place of the World View's plain update, as the
/// tween preview draws its sampled values.
pub trait FrameOverride {
    /// Update and draw one frame of `app`.
    fn draw(&self, app: &mut acacia_app::App) -> Result<(), FrameOverrideError>;
}

pub trait WorldViewConfiguration {
    fn apply(&self, world: &mut acacia_ecs::World) -> Result<Vec<String>, WorldViewError>;
}

/// Why a frame override could not draw its frame.
pub enum FrameOverrideError {
    /// The engine panicked, as a plain update can.
    Engine(acacia_app::TickPanic),
    /// The override failed; the view drops it and draws plain frames again.
    Override(String),
}

/// The World Views the editor's composition root hands the editor services.
pub struct WorldViews {
    pub viewport: Box<dyn WorldView>,
    pub asset_preview: Box<dyn WorldView>,
    pub game_view: Box<dyn WorldView>,
    pub thumbnails: Box<dyn WorldView>,
}

impl WorldViews {
    /// The visible surfaces, and the thumbnails' World View.
    pub fn split(self) -> (VisibleRenderers, Box<dyn WorldView>) {
        let Self {
            viewport,
            asset_preview,
            game_view,
            thumbnails,
        } = self;
        (
            VisibleRenderers {
                viewport,
                asset_preview,
                game_view,
            },
            thumbnails,
        )
    }
}

/// The selection the host mirrors into a World View: the selected nodes in
/// the order the host keeps them, with the active node moved last.
pub fn view_selection(snapshot: &acacia_editor::state::EditorPanelSnapshot) -> Vec<String> {
    active_last(&snapshot.selected_node_ids, &snapshot.selected_node_id)
}

/// `selected` with the `active` node moved last; an empty `active` adds none.
pub(crate) fn active_last(selected: &[String], active: &str) -> Vec<String> {
    let mut nodes: Vec<String> = selected
        .iter()
        .filter(|node| node.as_str() != active)
        .cloned()
        .collect();
    if !active.is_empty() {
        nodes.push(active.to_owned());
    }
    nodes
}
