//! The editor's renderer as the World View the render coordinator drives.

use std::sync::Arc;

use acacia_core::{AssetId, Entity, GizmoPivotMode, GizmoTool, NodePose3D, Rect, TransformSpace};
use acacia_editor::play::PlayUICanvasSnapshot;
use acacia_editor::play::frame_ring::FrameRing;
use acacia_editor::session::FrameSlotExporter;
use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_node::{NodeData, NodeFile};
use acacia_profiler::ProfilerSnapshot;
use glam::Vec3;

use super::ViewportRenderer;
use acacia_editor_host::viewport_contract::{ImportedAssetRefresh, Presentation, ViewportDebugStats, ViewportViewMode};
use acacia_editor_host::world_view::extensions::{WorldViewPointer, WorldViewPointerOutcome};
use acacia_editor_host::world_view::light_handles::LightEdit;
use acacia_editor_host::world_view::{
    FrameOverride, OrientationHit, ToolHandleOverlayVisual, ViewAxis, WorldView, WorldViewError,
};
use acacia_editor_protocol::viewport::{GizmoShape, SnapSettings, ToolHandle, ToolShape, ToolView};
use acacia_gizmos::{GizmoCameraView, GizmoSnapSpec};

macro_rules! drive_world_view {
    ($view:expr, $body:expr) => {{
        #[cfg(any(test, feature = "test-control"))]
        $view.apply_probe_actions();
        let result = $body;
        #[cfg(any(test, feature = "test-control"))]
        $view.publish_probe_observations();
        result
    }};
}

impl WorldView for ViewportRenderer {
    fn set_project_import_store(
        &mut self,
        project_root: std::path::PathBuf,
        target: acacia_asset::ImportTarget,
    ) -> Result<(), acacia_asset::AssetRegistryError> {
        drive_world_view!(self, { self.set_project_import_store(project_root, target) })
    }

    fn set_project_root(&mut self, project_root: std::path::PathBuf) {
        drive_world_view!(self, {
            self.set_project_root(project_root);
        })
    }

    fn apply_renderer_configuration(
        &mut self,
        configuration: &dyn acacia_editor_host::world_view::WorldViewConfiguration,
    ) -> Result<Vec<String>, WorldViewError> {
        drive_world_view!(self, {
            let dropped = configuration.apply(&mut self.app.world)?;
            self.invalidate_convergence();
            Ok(dropped)
        })
    }
    fn apply_runtime_snapshot(
        &mut self,
        live: &[NodeData],
        ui_snapshots: &[PlayUICanvasSnapshot],
    ) -> Result<(), WorldViewError> {
        drive_world_view!(self, {
            ViewportRenderer::apply_runtime_snapshot(self, live, ui_snapshots).map_err(WorldViewError::renderer)
        })
    }

    fn capture_frame(
        &mut self,
        surface: ViewportSurfaceKind,
        timeout: std::time::Duration,
    ) -> Result<Vec<u8>, WorldViewError> {
        drive_world_view!(self, {
            ViewportRenderer::capture_frame(self, surface, timeout).map_err(WorldViewError::renderer)
        })
    }

    fn clear_screen_camera_preview_target(&mut self) -> bool {
        drive_world_view!(self, { ViewportRenderer::clear_screen_camera_preview_target(self) })
    }

    fn clear_frame_override(&mut self) -> bool {
        drive_world_view!(self, { self.frame_override.take().is_some() })
    }

    fn draws_3d(&self) -> bool {
        self.view_3d.is_some()
    }

    fn drop_position_at(&self, x: f32, y: f32) -> [f32; 3] {
        ViewportRenderer::drop_position_at(self, x, y)
    }

    fn end_gizmo_drag(&mut self) {
        drive_world_view!(self, { ViewportRenderer::end_gizmo_drag(self) })
    }

    fn execute_command(&mut self, input: &str) -> acacia_console::CommandResult {
        drive_world_view!(self, { ViewportRenderer::execute_command(self, input) })
    }

    fn export_trace(&self) -> String {
        ViewportRenderer::export_trace(self)
    }

    fn fly_view(&mut self, dir: Vec3, dt: f32) {
        drive_world_view!(self, { ViewportRenderer::fly_view(self, dir, dt) })
    }

    fn follows_game_camera_effects(&self) -> bool {
        ViewportRenderer::follows_game_camera_effects(self)
    }

    fn frame_node(&mut self, node_id: &str) -> bool {
        drive_world_view!(self, { ViewportRenderer::frame_node(self, node_id) })
    }

    fn frame_node_bounds(&mut self, node_id: &str, center: Vec3, extents: Vec3) -> bool {
        drive_world_view!(self, {
            ViewportRenderer::frame_node_bounds(self, node_id, center, extents)
        })
    }

    fn frame_origin(&mut self) {
        drive_world_view!(self, { ViewportRenderer::frame_origin(self) })
    }

    fn frame_selected(&mut self) -> bool {
        drive_world_view!(self, { ViewportRenderer::frame_selected(self) })
    }

    fn frame_slot_exporter(&self) -> Option<Arc<dyn FrameSlotExporter>> {
        ViewportRenderer::frame_slot_exporter(self)
    }

    fn gizmo_drag_to(&self, x: f64, y: f64) -> Option<NodePose3D> {
        ViewportRenderer::gizmo_drag_to(self, x, y)
    }

    fn gpu_ready(&self) -> bool {
        ViewportRenderer::gpu_ready(self)
    }

    fn has_pending_readback(&self) -> bool {
        ViewportRenderer::has_pending_readback(self)
    }

    fn height(&self) -> u32 {
        ViewportRenderer::height(self)
    }

    fn loaded_world_bounds(&self) -> Option<([f32; 3], [f32; 3])> {
        ViewportRenderer::loaded_world_bounds(self)
    }

    fn look_view(&mut self, dx: f32, dy: f32) {
        drive_world_view!(self, { ViewportRenderer::look_view(self, dx, dy) })
    }

    fn navigation_overlay_visible(&self) -> bool {
        ViewportRenderer::navigation_overlay_visible(self)
    }

    fn needs_more_frames(&self) -> bool {
        ViewportRenderer::needs_more_frames(self)
    }

    fn orbit_view(&mut self, dx: f32, dy: f32) {
        drive_world_view!(self, { ViewportRenderer::orbit_view(self, dx, dy) })
    }

    fn pan_view(&mut self, dx: f32, dy: f32) {
        drive_world_view!(self, { ViewportRenderer::pan_view(self, dx, dy) })
    }

    fn pick_node_at(&self, x: f32, y: f32) -> Option<String> {
        ViewportRenderer::pick_node_at(self, x, y)
    }

    fn pipelines_need_frame(&self) -> bool {
        ViewportRenderer::pipelines_need_frame(self)
    }

    fn poll_pending_frame(&mut self) -> Option<Vec<u8>> {
        drive_world_view!(self, { ViewportRenderer::poll_pending_frame(self) })
    }

    fn present(&mut self, surface: ViewportSurfaceKind) -> Presentation {
        drive_world_view!(self, { ViewportRenderer::present(self, surface) })
    }

    fn present_ring_frame(&mut self, ring: &FrameRing) -> Presentation {
        drive_world_view!(self, { ViewportRenderer::present_ring_frame(self, ring) })
    }

    fn profiler_snapshot(&self, selected: Option<u64>) -> ProfilerSnapshot {
        ViewportRenderer::profiler_snapshot(self, selected)
    }

    fn profiling_enabled(&self) -> bool {
        ViewportRenderer::profiling_enabled(self)
    }

    fn ray_at(&self, x: f32, y: f32) -> ([f32; 3], [f32; 3]) {
        ViewportRenderer::ray_at(self, x, y)
    }

    fn read_presented_frame(&self) -> Result<(Vec<u8>, u32, u32), WorldViewError> {
        ViewportRenderer::read_presented_frame(self).map_err(WorldViewError::renderer)
    }

    fn refresh_imported_assets(
        &mut self,
        changed: &[AssetId],
        removed: &[AssetId],
    ) -> Result<ImportedAssetRefresh, WorldViewError> {
        drive_world_view!(self, {
            ViewportRenderer::refresh_imported_assets(self, changed, removed).map_err(WorldViewError::renderer)
        })
    }

    fn take_failed_loads(&mut self) -> Vec<acacia_asset::FailedLoad> {
        ViewportRenderer::take_failed_loads(self)
    }

    fn take_render_pipeline_diagnostics(&mut self) -> Vec<String> {
        ViewportRenderer::take_render_pipeline_diagnostics(self)
    }

    fn reload_runtime_world(&mut self, world: &NodeFile) -> Result<(), WorldViewError> {
        drive_world_view!(self, {
            ViewportRenderer::reload_runtime_world(self, world).map_err(WorldViewError::renderer)
        })
    }

    fn reload_world(&mut self, world: &NodeFile) -> Result<(), WorldViewError> {
        drive_world_view!(self, {
            ViewportRenderer::reload_world(self, world).map_err(WorldViewError::renderer)
        })
    }

    fn render_runtime(&mut self) -> Vec<u8> {
        drive_world_view!(self, { ViewportRenderer::render_runtime(self) })
    }

    fn resize(&mut self, width: u32, height: u32) {
        drive_world_view!(self, { ViewportRenderer::resize(self, width, height) })
    }

    fn resize_display(&mut self, width: u32, height: u32, scale_factor: f64) {
        drive_world_view!(self, {
            ViewportRenderer::resize_display(self, width, height, scale_factor)
        })
    }

    fn runtime_camera_status(&self) -> String {
        ViewportRenderer::runtime_camera_status(self)
    }

    fn scale_factor(&self) -> f64 {
        ViewportRenderer::scale_factor(self)
    }

    fn screen_point(&self, world: [f32; 3]) -> Option<[i32; 2]> {
        ViewportRenderer::screen_point(self, world)
    }

    fn selection(&self) -> &[String] {
        ViewportRenderer::selection(self)
    }

    fn sync_snapshot(&mut self, snapshot: &acacia_editor::state::EditorPanelSnapshot) {
        drive_world_view!(self, { self.sync_extension_snapshot(snapshot) })
    }

    fn extension_pointer(&mut self, pointer: WorldViewPointer) -> WorldViewPointerOutcome {
        drive_world_view!(self, { ViewportRenderer::extension_pointer(self, pointer) })
    }

    fn set_extension_gizmos(&mut self, shapes: Vec<GizmoShape>) {
        drive_world_view!(self, { ViewportRenderer::set_extension_gizmos(self, shapes) })
    }

    fn set_follow_game_camera_effects(&mut self, enabled: bool) {
        drive_world_view!(self, {
            ViewportRenderer::set_follow_game_camera_effects(self, enabled)
        })
    }

    fn set_frame_override(&mut self, frame: Box<dyn FrameOverride>) {
        drive_world_view!(self, {
            self.frame_override = Some(frame);
        })
    }

    fn set_gizmo_pivot(&mut self, pivot: GizmoPivotMode) {
        drive_world_view!(self, { ViewportRenderer::set_gizmo_pivot(self, pivot) })
    }

    fn set_gizmo_tool(&mut self, tool: GizmoTool) {
        drive_world_view!(self, { ViewportRenderer::set_gizmo_tool(self, tool) })
    }

    fn set_gizmo_visible(&mut self, visible: bool) {
        drive_world_view!(self, { ViewportRenderer::set_gizmo_visible(self, visible) })
    }

    fn set_snap_settings(&mut self, snap: SnapSettings) {
        drive_world_view!(self, {
            ViewportRenderer::set_snap_settings(
                self,
                GizmoSnapSpec {
                    enabled: snap.enabled,
                    move_step: snap.move_step,
                    rotate_rad: snap.rotate_degrees.to_radians(),
                    scale_step: snap.scale_step,
                },
            )
        })
    }

    fn set_transform_space(&mut self, space: TransformSpace) {
        drive_world_view!(self, { ViewportRenderer::set_transform_space(self, space) })
    }

    fn hover_gizmo(&mut self, x: f64, y: f64) -> bool {
        drive_world_view!(self, { ViewportRenderer::hover_gizmo(self, x, y) })
    }

    fn set_navigation_overlay_visible(&mut self, visible: bool) {
        drive_world_view!(self, {
            ViewportRenderer::set_navigation_overlay_visible(self, visible)
        })
    }

    fn set_profiling_enabled(&mut self, on: bool) {
        drive_world_view!(self, { ViewportRenderer::set_profiling_enabled(self, on) })
    }

    fn set_screen_camera_preview_target(&mut self, width: u32, height: u32, scale_factor: f64) -> bool {
        drive_world_view!(self, {
            ViewportRenderer::set_screen_camera_preview_target(self, width, height, scale_factor)
        })
    }

    fn set_selection(&mut self, nodes: &[String]) {
        drive_world_view!(self, { ViewportRenderer::set_selection(self, nodes) })
    }

    fn set_tool_shapes(&mut self, shapes: Vec<ToolShape>) {
        drive_world_view!(self, { ViewportRenderer::set_tool_shapes(self, shapes) })
    }

    fn set_tool_handles(&mut self, handles: Vec<ToolHandle>, visual: ToolHandleOverlayVisual) {
        drive_world_view!(self, { ViewportRenderer::set_tool_handles(self, handles, visual) })
    }

    fn tool_camera_view(&self) -> GizmoCameraView {
        ViewportRenderer::gizmo_camera_view(self)
    }

    fn pixel_snap_2d_step(&self, enabled: bool) -> Option<f32> {
        if !enabled || self.editor_2d_view_rect().is_none() {
            return None;
        }
        let ppu = self
            .view_2d
            .as_ref()
            .and_then(|view| view.pixels_per_unit(&self.app.world))
            .unwrap_or(100.0)
            .max(f32::EPSILON);
        Some(1.0 / ppu)
    }

    fn set_ui_selection_highlight(&mut self, acacia_id: Option<String>) {
        drive_world_view!(self, { ViewportRenderer::set_ui_selection_highlight(self, acacia_id) })
    }

    fn set_view_mode(&mut self, mode: ViewportViewMode) {
        drive_world_view!(self, { ViewportRenderer::set_view_mode(self, mode) })
    }

    fn show_preview_markers(&mut self, markers: &acacia_editor::package::PreviewMarkers, frame: bool) {
        drive_world_view!(self, { ViewportRenderer::show_preview_markers(self, markers, frame) })
    }

    fn shows_ring_frame(&self, ring: &FrameRing) -> bool {
        ViewportRenderer::shows_ring_frame(self, ring)
    }

    fn startup_stats(&self) -> ViewportDebugStats {
        ViewportRenderer::startup_stats(self)
    }

    fn tool_view(&self) -> ToolView {
        ViewportRenderer::tool_view(self)
    }

    fn trim_presentation(&mut self) {
        drive_world_view!(self, { ViewportRenderer::trim_presentation(self) })
    }

    fn try_begin_gizmo_drag(&mut self, x: f64, y: f64, start: NodePose3D) -> bool {
        drive_world_view!(self, { ViewportRenderer::try_begin_gizmo_drag(self, x, y, start) })
    }

    fn ui_document_element_at_normalized(&self, normalized: [f32; 2]) -> Option<String> {
        ViewportRenderer::ui_document_element_at_normalized(self, normalized)
    }

    fn view_mode(&self) -> ViewportViewMode {
        ViewportRenderer::view_mode(self)
    }

    fn width(&self) -> u32 {
        ViewportRenderer::width(self)
    }

    fn world(&self) -> Option<&acacia_ecs::World> {
        Some(&self.app.world)
    }

    fn world_mut(&mut self) -> Option<&mut acacia_ecs::World> {
        #[cfg(any(test, feature = "test-control"))]
        self.apply_probe_actions();
        Some(&mut self.app.world)
    }

    fn entity_node(&self, entity: Entity) -> Option<&str> {
        self.entity_to_node.get(&entity).map(String::as_str)
    }

    fn node_entity(&self, node: &str) -> Option<Entity> {
        self.entity_to_node
            .iter()
            .find_map(|(&entity, id)| (id == node).then_some(entity))
    }

    fn zoom_view(&mut self, delta: f32) {
        drive_world_view!(self, { ViewportRenderer::zoom_view(self, delta) })
    }

    fn extension_gizmos(&self) -> &[GizmoShape] {
        &self.extension_gizmos
    }

    fn debug_stats(&self) -> ViewportDebugStats {
        ViewportRenderer::debug_stats(self)
    }

    fn align_view(&mut self, axis: ViewAxis) {
        drive_world_view!(self, { ViewportRenderer::align_view(self, axis) })
    }

    fn orientation_at(&self, x: f64, y: f64) -> Option<OrientationHit> {
        ViewportRenderer::orientation_at(self, x, y)
    }

    fn apply_device_loss(&mut self, device_lost: bool) -> bool {
        drive_world_view!(self, { ViewportRenderer::apply_device_loss(self, device_lost) })
    }

    fn begin_light_drag(&mut self, x: f64, y: f64) -> Option<LightEdit> {
        drive_world_view!(self, { ViewportRenderer::begin_light_drag(self, x, y) })
    }

    fn light_drag_to(&mut self, x: f64, y: f64) -> Option<LightEdit> {
        drive_world_view!(self, { ViewportRenderer::light_drag_to(self, x, y) })
    }

    fn end_light_drag(&mut self, keep: bool) -> Option<LightEdit> {
        drive_world_view!(self, { ViewportRenderer::end_light_drag(self, keep) })
    }

    fn begin_anchor_drag(&mut self, x: f64, y: f64) -> bool {
        drive_world_view!(self, { ViewportRenderer::begin_anchor_drag(self, x, y) })
    }

    fn anchor_drag_to(&mut self, x: f64, y: f64) -> WorldViewPointerOutcome {
        drive_world_view!(self, { ViewportRenderer::anchor_drag_to(self, x, y) })
    }

    fn end_anchor_drag(&mut self, keep: bool) -> WorldViewPointerOutcome {
        drive_world_view!(self, { ViewportRenderer::end_anchor_drag(self, keep) })
    }

    fn nodes_in_rect(&self, rect: Rect) -> Vec<String> {
        ViewportRenderer::nodes_in_rect(self, rect)
    }

    fn set_marquee(&mut self, rect: Option<Rect>) {
        drive_world_view!(self, { ViewportRenderer::set_marquee(self, rect) })
    }
}
