//! Render-disabled viewport contract for editor builds without acacia-rendering.

use std::any::Any;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use acacia_asset::ImportTarget;
use acacia_console::CommandResult;
use acacia_core::AssetId;
use acacia_editor::play::PlayUiCanvasSnapshot;
use acacia_editor::play::frame_ring::FrameRing;
use acacia_editor::session::FrameSlotExporter;
use acacia_node::NodeFile;
use acacia_profiler::ProfilerSnapshot;
use glam::Vec3;

use crate::viewport_contract::{
    GizmoLine, GizmoPoint, ImportedAssetRefresh, Presentation, ToolShape, ToolView,
    TransformValues, ViewportDebugStats, ViewportViewMode,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GizmoTool {
    Move,
    Rotate,
    Scale,
}

pub struct ViewportRenderer {
    width: u32,
    height: u32,
    scale_factor: f64,
    frame: Vec<u8>,
    view_mode: ViewportViewMode,
    follow_game_camera_effects: bool,
    selected_node: Option<String>,
    extension_gizmos: Vec<GizmoLine>,
}

impl ViewportRenderer {
    #[cfg(feature = "editor-package-acacia-tweening")]
    pub fn set_tween_preview(
        &mut self,
        _clip: &acacia_tween::TweenClip,
        _bindings: &[crate::tween_preview::TweenPreviewBinding],
        _position: f64,
    ) -> Result<(), String> {
        Err("Tween viewport preview requires the rendering3d editor package".into())
    }

    #[cfg(feature = "editor-package-acacia-tweening")]
    pub fn clear_tween_preview(&mut self) -> bool {
        false
    }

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
            selected_node: None,
            extension_gizmos: Vec::new(),
        }
    }

    /// The same renderer as [`Self::new`], which opens no device in this build
    /// either.
    #[cfg(any(test, feature = "test-support"))]
    pub fn new_without_gpu(width: u32, height: u32) -> Self {
        Self::new(width, height)
    }

    /// Kept for the frame a rendering build would draw them over; this build
    /// draws none.
    pub fn set_extension_gizmos(&mut self, lines: Vec<GizmoLine>, _points: Vec<GizmoPoint>) {
        self.extension_gizmos = lines;
    }

    #[cfg(test)]
    pub(crate) fn extension_gizmos(&self) -> &[GizmoLine] {
        &self.extension_gizmos
    }

    pub fn set_project_import_store(
        &mut self,
        project_root: PathBuf,
        _target: ImportTarget,
    ) -> Result<(), acacia_asset::AssetRegistryError> {
        acacia_asset::ProjectImportStore::open(project_root).map(|_| ())
    }

    pub fn set_project_root(&mut self, _dir: PathBuf) {}

    pub fn execute_command(&mut self, _input: &str) -> CommandResult {
        CommandResult::Error(
            "viewport commands require the acacia-rendering editor package".to_string(),
        )
    }

    pub fn set_world(&mut self, _node_file: &NodeFile) -> Result<(), String> {
        Ok(())
    }

    pub fn reload_world(&mut self, _world: &NodeFile) -> Result<(), String> {
        Ok(())
    }

    pub fn reload_runtime_world(&mut self, _world: &NodeFile) -> Result<(), String> {
        Ok(())
    }

    pub fn refresh_imported_assets(
        &mut self,
        _changed: &[AssetId],
        _removed: &[AssetId],
    ) -> Result<ImportedAssetRefresh, String> {
        Ok(ImportedAssetRefresh::default())
    }

    pub fn loaded_world_bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        None
    }

    pub fn apply_runtime_snapshot(
        &mut self,
        _live: &[acacia_node::NodeData],
        ui_snapshots: &[PlayUiCanvasSnapshot],
    ) -> Result<(), String> {
        if ui_snapshots.is_empty() {
            Ok(())
        } else {
            Err("runtime UI snapshots require the acacia-rendering editor package".to_string())
        }
    }

    pub fn pick_node_at(&self, _x: f32, _y: f32) -> Option<String> {
        None
    }

    pub fn drop_position_at(&self, _x: f32, _y: f32) -> [f32; 3] {
        [0.0, 0.0, 0.0]
    }

    pub fn ray_at(&self, _x: f32, _y: f32) -> ([f32; 3], [f32; 3]) {
        ([0.0; 3], [0.0; 3])
    }

    pub fn screen_point(&self, _world: [f32; 3]) -> Option<[i32; 2]> {
        None
    }

    pub fn set_tool_shapes(&mut self, _shapes: Vec<ToolShape>) {}

    pub fn tool_view(&self) -> ToolView {
        ToolView {
            view_projection: glam::Mat4::IDENTITY.to_cols_array(),
            size: [1.0, 1.0],
        }
    }

    pub fn set_gizmo_tool(&mut self, _tool: GizmoTool) {}

    pub fn set_gizmo_visible(&mut self, _visible: bool) {}

    pub fn navigation_overlay_visible(&self) -> bool {
        false
    }

    pub fn set_navigation_overlay_visible(&mut self, _visible: bool) {}

    pub fn set_view_mode(&mut self, mode: ViewportViewMode) {
        self.view_mode = mode;
    }

    pub fn view_mode(&self) -> ViewportViewMode {
        self.view_mode
    }

    pub fn set_selection(&mut self, node_id: Option<String>) {
        self.selected_node = node_id;
    }

    pub fn selected_node_id(&self) -> Option<&str> {
        self.selected_node.as_deref()
    }

    pub fn frame_selected(&mut self) -> bool {
        false
    }

    pub fn frame_node(&mut self, _node_id: &str) -> bool {
        false
    }

    pub fn frame_node_bounds(&mut self, _node_id: &str, _center: Vec3, _extents: Vec3) -> bool {
        false
    }

    pub fn try_begin_gizmo_drag(&mut self, _x: f64, _y: f64, _start: TransformValues) -> bool {
        false
    }

    pub fn gizmo_drag_to(&self, _x: f64, _y: f64) -> Option<TransformValues> {
        None
    }

    pub fn end_gizmo_drag(&mut self) {}

    pub fn width(&self) -> u32 {
        self.width
    }

    pub fn height(&self) -> u32 {
        self.height
    }

    pub fn scale_factor(&self) -> f64 {
        self.scale_factor
    }

    pub fn set_screen_camera_preview_target(
        &mut self,
        _width: u32,
        _height: u32,
        _scale_factor: f64,
    ) -> bool {
        false
    }

    pub fn clear_screen_camera_preview_target(&mut self) -> bool {
        false
    }

    pub fn gpu_ready(&self) -> bool {
        false
    }

    pub fn needs_more_frames(&self) -> bool {
        false
    }

    pub fn follows_game_camera_effects(&self) -> bool {
        self.follow_game_camera_effects
    }

    pub fn set_follow_game_camera_effects(&mut self, enabled: bool) {
        self.follow_game_camera_effects = enabled;
    }

    pub fn has_pending_readback(&self) -> bool {
        false
    }

    pub fn poll_pending_frame(&mut self) -> Option<Vec<u8>> {
        None
    }

    pub fn render(&mut self) -> Vec<u8> {
        self.frame.clone()
    }

    pub fn capture_frame(
        &mut self,
        _surface: acacia_editor::viewport::ViewportSurfaceKind,
        _timeout: Duration,
    ) -> Result<Vec<u8>, String> {
        Err("viewport capture requires the rendering3d editor package".into())
    }

    pub fn present(
        &mut self,
        _surface: acacia_editor::viewport::ViewportSurfaceKind,
    ) -> Presentation {
        Presentation::Unavailable
    }

    pub fn present_ring_frame(
        &mut self,
        _ring: &FrameRing,
        _textures: Option<&(dyn Any + Send + Sync)>,
    ) -> Presentation {
        Presentation::Unavailable
    }

    /// A renderer that draws nothing makes no textures for Play to present
    /// into.
    pub fn frame_slot_exporter(&self) -> Option<Arc<dyn FrameSlotExporter>> {
        None
    }

    pub fn shows_ring_frame(&self, _ring: &FrameRing) -> bool {
        false
    }

    pub fn read_presented_frame(&self) -> Result<(Vec<u8>, u32, u32), String> {
        Err("viewport capture requires the rendering3d editor package".into())
    }

    pub fn trim_presentation(&mut self) {}

    pub fn render_runtime(&mut self) -> Vec<u8> {
        self.frame.clone()
    }

    pub fn runtime_camera_status(&self) -> String {
        format!(
            "Render package disabled | output {}x{}",
            self.width, self.height
        )
    }

    pub fn orbit_view(&mut self, _dx: f32, _dy: f32) {}

    pub fn pan_view(&mut self, _dx: f32, _dy: f32) {}

    pub fn look_view(&mut self, _dx: f32, _dy: f32) {}

    pub fn zoom_view(&mut self, _delta: f32) {}

    pub fn fly_view(&mut self, _dir: Vec3, _dt: f32) {}

    pub fn frame_origin(&mut self) {}

    pub fn wait_for_pending_readback(&mut self, _timeout: Duration) -> Option<Vec<u8>> {
        None
    }

    pub fn set_profiling_enabled(&mut self, _on: bool) {}

    pub fn profiling_enabled(&self) -> bool {
        false
    }

    pub fn export_trace(&self) -> String {
        "{\"traceEvents\":[]}".to_string()
    }

    pub fn profiler_snapshot(&self, _selected: Option<u64>) -> ProfilerSnapshot {
        ProfilerSnapshot {
            summaries: Vec::new(),
            selected_detail: None,
        }
    }

    pub fn debug_stats(&self) -> ViewportDebugStats {
        ViewportDebugStats::default()
    }

    pub(crate) fn pipelines_need_frame(&self) -> bool {
        false
    }

    pub fn startup_stats(&self) -> ViewportDebugStats {
        ViewportDebugStats::default()
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        self.resize_with_scale(width, height, 1.0);
    }

    pub fn resize_display(&mut self, width: u32, height: u32, scale_factor: f64) {
        self.resize_with_scale(width, height, scale_factor);
    }

    fn resize_with_scale(&mut self, width: u32, height: u32, scale_factor: f64) {
        self.width = width.max(1);
        self.height = height.max(1);
        self.scale_factor = sanitize_scale_factor(scale_factor);
        self.frame = opaque_black(self.width, self.height);
    }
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
