//! Render-disabled viewport contract for editor builds without acacia-rendering.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use acacia_asset::ImportTarget;
use acacia_console::CommandResult;
use acacia_core::{AssetId, GizmoPivotMode, GizmoTool, NodePose3D, Rect, TransformSpace};
use acacia_editor::play::PlayUICanvasSnapshot;
use acacia_editor::play::frame_ring::FrameRing;
use acacia_editor::session::FrameSlotExporter;
use acacia_node::NodeFile;
use acacia_profiler::{ProfilerSnapshot, ProfilerTarget};
use glam::Vec3;

use crate::viewport_contract::{ImportedAssetRefresh, Presentation, ViewportDebugStats, ViewportViewMode};
use crate::world_view::light_handles::LightEdit;
use crate::world_view::{FrameOverride, OrientationHit, ToolHandleOverlayVisual, ViewAxis, WorldView};
use acacia_editor_protocol::viewport::{GizmoShape, SnapSettings, ToolHandle, ToolShape, ToolView};
use acacia_gizmos::GizmoCameraView;

pub struct UnavailableWorldView {
    width: u32,
    height: u32,
    scale_factor: f64,
    frame: Vec<u8>,
    view_mode: ViewportViewMode,
    follow_game_camera_effects: bool,
    selection: Vec<String>,
    extension_gizmos: Vec<GizmoShape>,
}

impl UnavailableWorldView {
    pub fn new(width: u32, height: u32) -> Self {
        let width = width.max(1);
        let height = height.max(1);
        Self {
            width,
            height,
            scale_factor: 1.0,
            frame: opaque_black(width, height),
            view_mode: ViewportViewMode::D3,
            follow_game_camera_effects: false,
            selection: Vec::new(),
            extension_gizmos: Vec::new(),
        }
    }

    fn resize_with_scale(&mut self, width: u32, height: u32, scale_factor: f64) {
        self.width = width.max(1);
        self.height = height.max(1);
        self.scale_factor = sanitize_scale_factor(scale_factor);
        self.frame = opaque_black(self.width, self.height);
    }
}

impl WorldView for UnavailableWorldView {
    fn set_project_import_store(
        &mut self,
        project_root: PathBuf,
        _target: ImportTarget,
    ) -> Result<(), acacia_asset::AssetRegistryError> {
        acacia_asset::ProjectImportStore::open(project_root).map(|_| ())
    }

    fn set_project_root(&mut self, _project_root: PathBuf) {}

    fn apply_renderer_configuration(
        &mut self,
        _configuration: &dyn super::WorldViewConfiguration,
    ) -> Result<Vec<String>, super::WorldViewError> {
        Ok(Vec::new())
    }

    /// This view keeps no world for an override to draw.
    fn set_frame_override(&mut self, _frame: Box<dyn FrameOverride>) {}

    fn clear_frame_override(&mut self) -> bool {
        false
    }

    /// Kept for the frame a rendering build would draw them over; this build
    /// draws none.
    fn set_extension_gizmos(&mut self, shapes: Vec<GizmoShape>) {
        self.extension_gizmos = shapes;
    }

    fn execute_command(&mut self, _input: &str) -> CommandResult {
        CommandResult::Error("viewport commands require the acacia-rendering editor package".to_string())
    }

    fn reload_world(&mut self, _world: &NodeFile) -> Result<(), super::WorldViewError> {
        Ok(())
    }

    /// This view draws no world, so it shows every move of one.
    fn move_nodes(&mut self, _nodes: &[acacia_node::NodeData]) -> bool {
        true
    }

    fn reload_runtime_world(&mut self, _world: &NodeFile) -> Result<(), super::WorldViewError> {
        Ok(())
    }

    fn take_failed_loads(&mut self) -> Vec<acacia_asset::FailedLoad> {
        Vec::new()
    }

    fn refresh_imported_assets(
        &mut self,
        _changed: &[AssetId],
        _removed: &[AssetId],
    ) -> Result<ImportedAssetRefresh, super::WorldViewError> {
        Ok(ImportedAssetRefresh::default())
    }

    fn loaded_world_bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        None
    }

    fn apply_runtime_snapshot(
        &mut self,
        _live: &[acacia_node::NodeData],
        ui_snapshots: &[PlayUICanvasSnapshot],
    ) -> Result<(), super::WorldViewError> {
        if ui_snapshots.is_empty() {
            Ok(())
        } else {
            Err(super::WorldViewError::UISnapshotsRequireRendering)
        }
    }

    fn pick_node_at(&self, _x: f32, _y: f32) -> Option<String> {
        None
    }

    fn draws_3d(&self) -> bool {
        false
    }

    fn drop_position_at(&self, _x: f32, _y: f32) -> [f32; 3] {
        [0.0, 0.0, 0.0]
    }

    fn ray_at(&self, _x: f32, _y: f32) -> ([f32; 3], [f32; 3]) {
        ([0.0; 3], [0.0, 0.0, -1.0])
    }

    fn screen_point(&self, _world: [f32; 3]) -> Option<[i32; 2]> {
        None
    }

    fn set_tool_shapes(&mut self, _shapes: Vec<ToolShape>) {}

    fn set_tool_handles(&mut self, _handles: Vec<ToolHandle>, _visual: ToolHandleOverlayVisual) {}

    fn tool_camera_view(&self) -> GizmoCameraView {
        let size = glam::Vec2::new(self.width as f32, self.height as f32);
        let cam = match self.view_mode {
            ViewportViewMode::D2 => GizmoCameraView::orthographic_2d(glam::Vec2::ZERO, 10.0, size),
            ViewportViewMode::D3 => GizmoCameraView::perspective(
                Vec3::new(0.0, 0.0, 10.0),
                Vec3::ZERO,
                Vec3::Y,
                core::f32::consts::FRAC_PI_3,
                size,
                0.1,
                200.0,
            ),
        };
        cam.with_scale_factor(self.scale_factor as f32)
    }

    fn tool_view(&self) -> ToolView {
        ToolView {
            view_projection: glam::Mat4::IDENTITY.to_cols_array(),
            size: [1.0, 1.0],
        }
    }

    fn set_gizmo_pivot(&mut self, _pivot: GizmoPivotMode) {}

    fn set_gizmo_tool(&mut self, _tool: GizmoTool) {}

    fn set_gizmo_visible(&mut self, _visible: bool) {}

    fn set_snap_settings(&mut self, _snap: SnapSettings) {}

    fn set_transform_space(&mut self, _space: TransformSpace) {}

    fn hover_gizmo(&mut self, _x: f64, _y: f64) -> bool {
        false
    }

    fn navigation_overlay_visible(&self) -> bool {
        false
    }

    fn set_navigation_overlay_visible(&mut self, _visible: bool) {}

    fn set_view_mode(&mut self, mode: ViewportViewMode) {
        self.view_mode = mode;
    }

    fn view_mode(&self) -> ViewportViewMode {
        self.view_mode
    }

    fn set_selection(&mut self, nodes: &[String]) {
        nodes.clone_into(&mut self.selection);
    }

    fn set_ui_selection_highlight(&mut self, _acacia_id: Option<String>) {}

    fn world(&self) -> Option<&acacia_ecs::World> {
        None
    }

    fn world_mut(&mut self) -> Option<&mut acacia_ecs::World> {
        None
    }

    fn entity_node(&self, _entity: acacia_core::Entity) -> Option<&str> {
        None
    }

    fn node_entity(&self, _node: &str) -> Option<acacia_core::Entity> {
        None
    }

    fn ui_document_element_at_normalized(&self, _normalized: [f32; 2]) -> Option<String> {
        None
    }

    fn selection(&self) -> &[String] {
        &self.selection
    }

    fn sync_snapshot(&mut self, _snapshot: &acacia_editor::state::EditorPanelSnapshot) {}

    fn extension_pointer(
        &mut self,
        _pointer: crate::world_view::extensions::WorldViewPointer,
    ) -> crate::world_view::extensions::WorldViewPointerOutcome {
        crate::world_view::extensions::WorldViewPointerOutcome::Ignored
    }

    fn frame_selected(&mut self) -> bool {
        false
    }

    fn frame_node(&mut self, _node_id: &str) -> bool {
        false
    }

    fn frame_node_bounds(&mut self, _node_id: &str, _center: Vec3, _extents: Vec3) -> bool {
        false
    }

    fn try_begin_gizmo_drag(&mut self, _x: f64, _y: f64, _start: NodePose3D) -> bool {
        false
    }

    fn gizmo_drag_to(&self, _x: f64, _y: f64) -> Option<NodePose3D> {
        None
    }

    fn end_gizmo_drag(&mut self) {}

    fn width(&self) -> u32 {
        self.width
    }

    fn height(&self) -> u32 {
        self.height
    }

    fn scale_factor(&self) -> f64 {
        self.scale_factor
    }

    fn set_screen_camera_preview_target(&mut self, _width: u32, _height: u32, _scale_factor: f64) -> bool {
        false
    }

    fn clear_screen_camera_preview_target(&mut self) -> bool {
        false
    }

    fn gpu_ready(&self) -> bool {
        false
    }

    fn needs_more_frames(&self) -> bool {
        false
    }

    fn follows_game_camera_effects(&self) -> bool {
        self.follow_game_camera_effects
    }

    fn set_follow_game_camera_effects(&mut self, enabled: bool) {
        self.follow_game_camera_effects = enabled;
    }

    fn has_pending_readback(&self) -> bool {
        false
    }

    fn poll_pending_frame(&mut self) -> Option<Vec<u8>> {
        None
    }

    fn capture_frame(
        &mut self,
        _surface: acacia_editor::viewport::ViewportSurfaceKind,
        _timeout: Duration,
    ) -> Result<Vec<u8>, super::WorldViewError> {
        Err(super::WorldViewError::CaptureRequiresRendering3d)
    }

    fn present(&mut self, _surface: acacia_editor::viewport::ViewportSurfaceKind) -> Presentation {
        Presentation::Unavailable
    }

    fn present_ring_frame(&mut self, _ring: &FrameRing) -> Presentation {
        Presentation::Unavailable
    }

    /// A renderer that draws nothing makes no textures for Play to present
    /// into.
    fn frame_slot_exporter(&self) -> Option<Arc<dyn FrameSlotExporter>> {
        None
    }

    /// This view draws no 3D world to stand them in.
    fn show_preview_markers(&mut self, _markers: &acacia_editor::package::PreviewMarkers, _frame: bool) {}

    fn shows_ring_frame(&self, _ring: &FrameRing) -> bool {
        false
    }

    fn read_presented_frame(&self) -> Result<(Vec<u8>, u32, u32), super::WorldViewError> {
        Err(super::WorldViewError::CaptureRequiresRendering3d)
    }

    fn trim_presentation(&mut self) {}

    fn render_runtime(&mut self) -> Vec<u8> {
        self.frame.clone()
    }

    fn runtime_camera_status(&self) -> String {
        format!("Render package disabled | output {}x{}", self.width, self.height)
    }

    fn orbit_view(&mut self, _dx: f32, _dy: f32) {}

    fn pan_view(&mut self, _dx: f32, _dy: f32) {}

    fn look_view(&mut self, _dx: f32, _dy: f32) {}

    fn zoom_view(&mut self, _delta: f32) {}

    fn fly_view(&mut self, _dir: Vec3, _dt: f32) {}

    fn frame_origin(&mut self) {}

    fn set_profiling_enabled(&mut self, _on: bool) {}

    fn profiling_enabled(&self) -> bool {
        false
    }

    fn export_trace(&self) -> String {
        "{\"traceEvents\":[]}".to_string()
    }

    fn profiler_snapshot(&self, _selected: Option<u64>) -> ProfilerSnapshot {
        ProfilerSnapshot {
            target: ProfilerTarget::EditorViewport,
            summaries: Vec::new(),
            selected_frame: None,
        }
    }

    fn pipelines_need_frame(&self) -> bool {
        false
    }

    fn startup_stats(&self) -> ViewportDebugStats {
        ViewportDebugStats::default()
    }

    fn resize(&mut self, width: u32, height: u32) {
        self.resize_with_scale(width, height, 1.0);
    }

    fn resize_display(&mut self, width: u32, height: u32, scale_factor: f64) {
        self.resize_with_scale(width, height, scale_factor);
    }

    fn extension_gizmos(&self) -> &[GizmoShape] {
        &self.extension_gizmos
    }

    fn debug_stats(&self) -> ViewportDebugStats {
        ViewportDebugStats::default()
    }

    fn align_view(&mut self, _axis: ViewAxis) {}

    fn orientation_at(&self, _x: f64, _y: f64) -> Option<OrientationHit> {
        None
    }

    /// This view keeps no device to lose.
    fn apply_device_loss(&mut self, _device_lost: bool) -> bool {
        false
    }

    fn begin_light_drag(&mut self, _x: f64, _y: f64) -> Option<LightEdit> {
        None
    }

    fn light_drag_to(&mut self, _x: f64, _y: f64) -> Option<LightEdit> {
        None
    }

    fn end_light_drag(&mut self, _keep: bool) -> Option<LightEdit> {
        None
    }

    fn begin_anchor_drag(&mut self, _x: f64, _y: f64) -> bool {
        false
    }

    fn anchor_drag_to(&mut self, _x: f64, _y: f64) -> crate::world_view::extensions::WorldViewPointerOutcome {
        crate::world_view::extensions::WorldViewPointerOutcome::Ignored
    }

    fn end_anchor_drag(&mut self, _keep: bool) -> crate::world_view::extensions::WorldViewPointerOutcome {
        crate::world_view::extensions::WorldViewPointerOutcome::Ignored
    }

    fn nodes_in_rect(&self, _rect: Rect) -> Vec<String> {
        Vec::new()
    }

    fn set_marquee(&mut self, _rect: Option<Rect>) {}
}

fn opaque_black(width: u32, height: u32) -> Vec<u8> {
    let mut frame = vec![0; width as usize * height as usize * 4];
    for pixel in frame.as_chunks_mut::<4>().0 {
        pixel[3] = 255;
    }
    frame
}

fn sanitize_scale_factor(scale_factor: f64) -> f64 {
    if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    }
}

#[cfg(test)]
#[path = "../tests/world_view_unavailable.rs"]
mod tests;
