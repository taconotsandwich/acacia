use std::cell::{Ref, RefCell, RefMut};
use std::rc::Rc;
use std::time::Duration;

use acacia_console::CommandResult;
use acacia_core::AssetId;
use acacia_editor::session::PlayFrame;
use acacia_editor::state::EditorTool;
use acacia_node::NodeFile;
use acacia_profiler::ProfilerSnapshot;

use crate::viewport_contract::{
    GizmoTool, ImportedAssetRefresh, TransformValues, ViewportDebugStats, ViewportRenderer,
    ViewportViewMode,
};

use super::game_view_metrics::RenderBufferMetrics;
use super::viewport_preview_key::ViewportPreviewKey;

pub(super) struct VisibleRenderers {
    pub(super) viewport: ViewportRenderer,
    pub(super) asset_preview: ViewportRenderer,
    pub(super) game_view: ViewportRenderer,
}

pub(super) mod surfaces;

pub(super) enum GameViewCapture<'a> {
    Play(&'a PlayFrame),
    Authoring(&'a NodeFile),
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(super) struct TimelineScrubState {
    active: bool,
}

impl TimelineScrubState {
    #[cfg(feature = "editor-package-acacia-timeline")]
    pub(super) fn begin(&mut self) {
        self.active = true;
    }

    pub(super) fn is_active(&self) -> bool {
        self.active
    }

    pub(super) fn end(&mut self) -> bool {
        std::mem::take(&mut self.active)
    }
}

/// Sole owner of the shell's engine-backed render surfaces and their scheduling
/// state. Clones share this coordinator; individual renderers and redraw budgets
/// never escape as independently-owned handles.
#[derive(Clone)]
pub(super) struct RenderCoordinator {
    state: Rc<RefCell<Option<RenderState>>>,
}

struct RenderState {
    viewport: ViewportRenderer,
    asset_preview: ViewportRenderer,
    game_view: ViewportRenderer,
    viewport_requests: u8,
    asset_preview_requests: u8,
    game_view_requests: u8,
    active_viewport_preview: Option<ViewportPreviewKey>,
    active_asset_preview: Option<ViewportPreviewKey>,
    timeline_scrub: TimelineScrubState,
}

impl RenderCoordinator {
    pub(super) fn new(renderers: VisibleRenderers, initial_requests: u8) -> Self {
        let VisibleRenderers {
            viewport,
            asset_preview,
            game_view,
        } = renderers;
        Self {
            state: Rc::new(RefCell::new(Some(RenderState {
                viewport,
                asset_preview,
                game_view,
                viewport_requests: initial_requests,
                asset_preview_requests: initial_requests,
                game_view_requests: initial_requests,
                active_viewport_preview: None,
                active_asset_preview: None,
                timeline_scrub: TimelineScrubState::default(),
            }))),
        }
    }

    fn state(&self) -> Ref<'_, RenderState> {
        Ref::map(self.state.borrow(), |state| {
            state.as_ref().expect("render coordinator is shut down")
        })
    }

    fn state_mut(&self) -> RefMut<'_, RenderState> {
        RefMut::map(self.state.borrow_mut(), |state| {
            state.as_mut().expect("render coordinator is shut down")
        })
    }

    pub(super) fn shutdown(&self) {
        drop(self.state.borrow_mut().take());
    }

    pub(super) fn frame_viewport_selection(&self) -> bool {
        self.state_mut().viewport.frame_selected()
    }

    pub(super) fn selected_viewport_node_id(&self) -> Option<String> {
        self.state().viewport.selected_node_id().map(str::to_string)
    }

    pub(super) fn frame_viewport_node(&self, node_id: &str) -> bool {
        self.state_mut().viewport.frame_node(node_id)
    }

    pub(super) fn frame_viewport_origin(&self) {
        self.state_mut().viewport.frame_origin();
    }

    pub(super) fn set_viewport_view_mode(&self, mode: ViewportViewMode) {
        self.state_mut().viewport.set_view_mode(mode);
    }

    pub(super) fn set_navigation_overlay_visible(&self, visible: bool) {
        self.state_mut()
            .viewport
            .set_navigation_overlay_visible(visible);
    }

    pub(super) fn begin_gizmo_drag(&self, x: f64, y: f64, start: TransformValues) -> bool {
        self.state_mut().viewport.try_begin_gizmo_drag(x, y, start)
    }

    pub(super) fn pick_viewport_node(&self, x: f32, y: f32) -> Option<String> {
        self.state().viewport.pick_node_at(x, y)
    }

    pub(super) fn end_gizmo_drag(&self) {
        self.state_mut().viewport.end_gizmo_drag();
    }

    pub(super) fn update_gizmo_drag(
        &self,
        x: f64,
        y: f64,
    ) -> (Option<TransformValues>, Option<String>) {
        let state = self.state();
        (
            state.viewport.gizmo_drag_to(x, y),
            state.viewport.selected_node_id().map(str::to_string),
        )
    }

    pub(super) fn orbit_viewport(&self, dx: f32, dy: f32) {
        self.state_mut().viewport.orbit_view(dx, dy);
    }

    pub(super) fn pan_viewport(&self, dx: f32, dy: f32) {
        self.state_mut().viewport.pan_view(dx, dy);
    }

    pub(super) fn look_viewport(&self, dx: f32, dy: f32) {
        self.state_mut().viewport.look_view(dx, dy);
    }

    pub(super) fn zoom_viewport(&self, delta: f32) {
        self.state_mut().viewport.zoom_view(delta);
    }

    pub(super) fn viewport_drop_position(&self, x: f32, y: f32) -> [f32; 3] {
        self.state().viewport.drop_position_at(x, y)
    }

    #[cfg(feature = "editor-package-acacia-ui")]
    pub(super) fn pick_asset_preview_element(&self, normalized: [f32; 2]) -> Option<String> {
        self.state()
            .asset_preview
            .ui_document_element_at_normalized(normalized)
    }

    pub(super) fn profiler_snapshot(&self, selected: Option<u64>) -> ProfilerSnapshot {
        self.state().viewport.profiler_snapshot(selected)
    }

    pub(super) fn request_viewport(&self, frames: u8) {
        request_frames(&mut self.state_mut().viewport_requests, frames);
    }

    pub(super) fn request_asset_preview(&self, frames: u8) {
        request_frames(&mut self.state_mut().asset_preview_requests, frames);
    }

    pub(super) fn request_game_view(&self, frames: u8) {
        request_frames(&mut self.state_mut().game_view_requests, frames);
    }

    pub(super) fn invalidate_asset_preview(&self) {
        self.state_mut().active_asset_preview = None;
    }

    pub(super) fn timeline_scrub_active(&self) -> bool {
        self.state().timeline_scrub.is_active()
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    pub(super) fn end_timeline_scrub(&self) -> bool {
        self.state_mut().timeline_scrub.end()
    }

    pub(super) fn reload_authoring_world(&self, world: &NodeFile) -> Result<(), String> {
        let mut state = self.state_mut();
        let viewport_reload = state.viewport.reload_world(world).map(|()| {
            state.active_viewport_preview = Some(ViewportPreviewKey::World);
        });
        // The surfaces are independent. Keep Game View current even when the
        // authoring viewport rejected this reload, then report the first error.
        let game_view_reload = state.game_view.reload_runtime_world(world);
        if let Err(error) = viewport_reload {
            return Err(format!("reflect reload failed: {error}"));
        }
        if let Err(error) = game_view_reload {
            return Err(format!("reflect game view reload failed: {error}"));
        }
        request_frames(
            &mut state.viewport_requests,
            super::VIEWPORT_SETTLE_FRAME_REQUESTS,
        );
        request_frames(
            &mut state.game_view_requests,
            super::VIEWPORT_SETTLE_FRAME_REQUESTS,
        );
        Ok(())
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    pub(super) fn preview_timeline_world(&self, world: &NodeFile) -> bool {
        let mut state = self.state_mut();
        let viewport_loaded = state.viewport.reload_world(world).is_ok();
        if viewport_loaded {
            request_frames(
                &mut state.viewport_requests,
                super::VIEWPORT_SETTLE_FRAME_REQUESTS,
            );
        }
        let game_view_loaded = state.game_view.reload_runtime_world(world).is_ok();
        if game_view_loaded {
            request_frames(
                &mut state.game_view_requests,
                super::VIEWPORT_SETTLE_FRAME_REQUESTS,
            );
        }
        if viewport_loaded || game_view_loaded {
            state.timeline_scrub.begin();
        }
        viewport_loaded || game_view_loaded
    }

    pub(super) fn clear_timeline_scrub(&self) {
        self.state_mut().timeline_scrub.end();
    }

    pub(super) fn refresh_imported_assets(
        &self,
        changed: &[AssetId],
        removed: &[AssetId],
    ) -> Result<(), String> {
        let mut state = self.state_mut();
        let _: ImportedAssetRefresh = state.viewport.refresh_imported_assets(changed, removed)?;
        state
            .asset_preview
            .refresh_imported_assets(changed, removed)?;
        state.game_view.refresh_imported_assets(changed, removed)?;
        Ok(())
    }

    pub(super) fn reset_asset_preview_and_request_all(&self, frames: u8) {
        let mut state = self.state_mut();
        state.active_asset_preview = None;
        request_frames(&mut state.viewport_requests, frames);
        request_frames(&mut state.asset_preview_requests, frames);
        request_frames(&mut state.game_view_requests, frames);
    }

    pub(super) fn execute_viewport_command(&self, command: &str) -> CommandResult {
        self.state_mut().viewport.execute_command(command)
    }

    pub(super) fn set_profiling_enabled(&self, enabled: bool) {
        self.state_mut().viewport.set_profiling_enabled(enabled);
    }

    pub(super) fn export_trace(&self) -> String {
        self.state().viewport.export_trace()
    }

    pub(super) fn set_viewport_tool(&self, tool: &EditorTool) -> i32 {
        let mut state = self.state_mut();
        let renderer = &mut state.viewport;
        match tool {
            EditorTool::Select => {
                renderer.set_gizmo_visible(false);
                0
            }
            EditorTool::Rotate => {
                renderer.set_gizmo_visible(true);
                renderer.set_gizmo_tool(GizmoTool::Rotate);
                2
            }
            EditorTool::Scale => {
                renderer.set_gizmo_visible(true);
                renderer.set_gizmo_tool(GizmoTool::Scale);
                3
            }
            EditorTool::Move => {
                renderer.set_gizmo_visible(true);
                renderer.set_gizmo_tool(GizmoTool::Move);
                1
            }
        }
    }

    pub(super) fn set_viewport_selection(&self, selection: Option<String>) {
        self.state_mut().viewport.set_selection(selection);
    }

    pub(super) fn apply_play_snapshot(&self, frame: &PlayFrame) -> Result<(), String> {
        let mut state = self.state_mut();
        state
            .viewport
            .apply_runtime_snapshot(&frame.live, &frame.ui_canvases)
            .map_err(|error| format!("step viewport snapshot apply failed: {error}"))?;
        state
            .game_view
            .apply_runtime_snapshot(&frame.live, &frame.ui_canvases)
            .map_err(|error| format!("step game view snapshot apply failed: {error}"))?;
        request_frames(
            &mut state.viewport_requests,
            super::VIEWPORT_SINGLE_FRAME_REQUEST,
        );
        request_frames(
            &mut state.game_view_requests,
            super::VIEWPORT_SINGLE_FRAME_REQUEST,
        );
        Ok(())
    }

    pub(super) fn seed_play_world(&self, world: &NodeFile) -> Result<(), String> {
        let mut state = self.state_mut();
        state
            .viewport
            .reload_world(world)
            .map_err(|error| format!("enter-play viewport seed failed: {error}"))?;
        state
            .game_view
            .reload_runtime_world(world)
            .map_err(|error| format!("enter-play game view seed failed: {error}"))?;
        request_frames(
            &mut state.viewport_requests,
            super::VIEWPORT_SINGLE_FRAME_REQUEST,
        );
        request_frames(
            &mut state.game_view_requests,
            super::VIEWPORT_SINGLE_FRAME_REQUEST,
        );
        Ok(())
    }

    pub(super) fn restore_play_world(&self, world: &NodeFile) -> Result<(), String> {
        let mut state = self.state_mut();
        state
            .viewport
            .reload_world(world)
            .map_err(|error| format!("exit-play reload failed: {error}"))?;
        state
            .game_view
            .reload_runtime_world(world)
            .map_err(|error| format!("exit-play game view reload failed: {error}"))?;
        request_frames(
            &mut state.viewport_requests,
            super::VIEWPORT_SETTLE_FRAME_REQUESTS,
        );
        request_frames(
            &mut state.game_view_requests,
            super::VIEWPORT_SETTLE_FRAME_REQUESTS,
        );
        Ok(())
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    pub(super) fn render_timeline_frame(
        &self,
        world: &NodeFile,
    ) -> Result<(Vec<u8>, u32, u32), String> {
        let mut state = self.state_mut();
        state.viewport.reload_world(world)?;
        state.timeline_scrub.begin();
        let mut bytes = state.viewport.render();
        if let Some(frame) = state
            .viewport
            .wait_for_pending_readback(Duration::from_millis(25))
        {
            bytes = frame;
        }
        let width = state.viewport.width();
        let height = state.viewport.height();
        request_frames(
            &mut state.viewport_requests,
            super::VIEWPORT_SETTLE_FRAME_REQUESTS,
        );
        Ok((bytes, width, height))
    }

    pub(super) fn capture_viewport(
        &self,
        width: Option<u32>,
        height: Option<u32>,
        preview_target: Option<RenderBufferMetrics>,
    ) -> Result<(Vec<u8>, u32, u32), String> {
        let mut state = self.state_mut();
        let renderer = &mut state.viewport;
        let original_size = (renderer.width(), renderer.height());
        let original_scale = renderer.scale_factor();
        let resized_for_capture = width.is_some() && height.is_some();
        if let (Some(width), Some(height)) = (width, height) {
            renderer.resize(width.clamp(1, 4096), height.clamp(1, 4096));
        }
        if let Some(metrics) = preview_target {
            let (target_width, target_height) = metrics.size();
            renderer.set_screen_camera_preview_target(
                target_width,
                target_height,
                metrics.scale_factor,
            );
        } else {
            renderer.clear_screen_camera_preview_target();
        }
        let mut bytes = renderer.render();
        if let Some(frame) = renderer.wait_for_pending_readback(Duration::from_millis(25)) {
            bytes = frame;
        }
        let captured_size = (renderer.width(), renderer.height());
        if resized_for_capture {
            renderer.resize_display(original_size.0, original_size.1, original_scale);
        }
        Ok((bytes, captured_size.0, captured_size.1))
    }

    pub(super) fn game_view_size(&self) -> (u32, u32) {
        let state = self.state();
        (state.game_view.width(), state.game_view.height())
    }

    pub(super) fn viewport_size(&self) -> (u32, u32) {
        let state = self.state();
        (state.viewport.width(), state.viewport.height())
    }

    pub(super) fn capture_game_view(
        &self,
        width: Option<u32>,
        height: Option<u32>,
        content: GameViewCapture<'_>,
    ) -> Result<(Vec<u8>, u32, u32), String> {
        let mut state = self.state_mut();
        let renderer = &mut state.game_view;
        let original_size = (renderer.width(), renderer.height());
        let original_scale = renderer.scale_factor();
        let resized_for_capture = width.is_some() && height.is_some();
        if let (Some(width), Some(height)) = (width, height) {
            renderer.resize(width.clamp(1, 4096), height.clamp(1, 4096));
        }
        let load_result = match content {
            GameViewCapture::Play(frame) => renderer
                .apply_runtime_snapshot(&frame.live, &frame.ui_canvases)
                .map_err(|error| format!("game view snapshot apply failed: {error}")),
            GameViewCapture::Authoring(world) => renderer
                .reload_runtime_world(world)
                .map_err(|error| format!("game view reload failed: {error}")),
        };
        if let Err(error) = load_result {
            if resized_for_capture {
                renderer.resize_display(original_size.0, original_size.1, original_scale);
            }
            return Err(error);
        }
        let mut bytes = renderer.render_runtime();
        if let Some(frame) = renderer.wait_for_pending_readback(Duration::from_millis(25)) {
            bytes = frame;
        }
        let captured_size = (renderer.width(), renderer.height());
        if resized_for_capture {
            renderer.resize_display(original_size.0, original_size.1, original_scale);
        }
        Ok((bytes, captured_size.0, captured_size.1))
    }
}

pub(super) fn request_frames(pending: &mut u8, frames: u8) {
    *pending = (*pending).max(frames);
}

pub(super) fn consume_frame_request(pending: &mut u8, drive_continuously: bool) {
    if !drive_continuously && *pending > 0 {
        *pending -= 1;
    }
}

pub(super) fn editor_surface_should_render(
    drive_continuously: bool,
    visible: bool,
    requested_frames: u8,
    size_changed: bool,
    live_frame_available: bool,
) -> bool {
    drive_continuously
        || (visible && (requested_frames > 0 || size_changed || live_frame_available))
}

pub(super) fn viewport_needs_startup_render(stats: &ViewportDebugStats) -> bool {
    if stats.asset_loading > 0 {
        return true;
    }
    if stats.asset_failed > 0 || stats.asset_missing > 0 {
        return false;
    }

    let expects_2d_content = stats.asset_preload_sprites > 0 || stats.asset_preload_tilesets > 0;
    expects_2d_content
        && stats.prepared_viewable_atlases == 0
        && stats.prepared_tile_viewable_atlases == 0
}
