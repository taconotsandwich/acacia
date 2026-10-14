use std::cell::{Ref, RefCell, RefMut};
use std::rc::Rc;
use std::time::{Duration, Instant};

use acacia_console::CommandResult;
use acacia_core::AssetId;
use acacia_editor::session::{ComponentFrameBounds, EditorSession, PlayFrame};
use acacia_editor::state::ToolId;
use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_node::NodeFile;
use acacia_profiler::ProfilerSnapshot;

use crate::viewport_contract::{
    ImportedAssetRefresh, ToolShape, ToolView, TransformValues, ViewportRenderer, ViewportViewMode,
};

use crate::game_view_metrics::RenderBufferMetrics;
use crate::viewport_preview_key::ViewportPreviewKey;

/// How long a capture request waits for its assets, frame and readback.
#[cfg(not(test))]
const CAPTURE_TIMEOUT: Duration = Duration::from_secs(2);
#[cfg(test)]
const CAPTURE_TIMEOUT: Duration = TEST_CAPTURE_TIMEOUT;

/// How long a test's capture may take before it fails as hung. Every test in
/// the process draws on the one shared device, so a capture's readback also
/// waits behind the work other running tests submitted; this bounds a hang,
/// not the cost of a frame.
#[cfg(any(test, feature = "benchmarks"))]
pub const TEST_CAPTURE_TIMEOUT: Duration = Duration::from_secs(60);

pub struct VisibleRenderers {
    pub viewport: ViewportRenderer,
    pub asset_preview: ViewportRenderer,
    pub game_view: ViewportRenderer,
}

pub mod gizmos;
pub mod readback;
pub mod refresh;
mod requests;
pub use requests::{
    VIEWPORT_SETTLE_FRAME_REQUESTS, VIEWPORT_SINGLE_FRAME_REQUEST, consume_frame_request,
    editor_surface_should_render, request_frames, viewport_needs_startup_render,
};
pub mod surfaces;
pub mod tick;
mod timeline;
#[cfg(any(test, feature = "benchmarks"))]
#[cfg(feature = "editor-package-acacia-rendering3d")]
mod workload_access;
pub use timeline::{TimelineScrubEnd, TimelineScrubUpdate};
#[cfg(feature = "editor-package-acacia-tweening")]
mod tween;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct TimelineScrubState {
    active: bool,
}

impl TimelineScrubState {
    #[cfg(any(
        feature = "editor-package-acacia-timeline",
        feature = "editor-package-acacia-tweening"
    ))]
    pub fn begin(&mut self) {
        self.active = true;
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn end(&mut self) -> bool {
        std::mem::take(&mut self.active)
    }
}

/// Sole owner of the editor's engine-backed render surfaces and their scheduling
/// state. Clones share this coordinator; individual renderers and redraw budgets
/// never escape as independently-owned handles.
#[derive(Clone)]
pub struct RenderCoordinator {
    state: Rc<RefCell<Option<RenderState>>>,
}

struct RenderState {
    last_tick: Instant,
    viewport: ViewportRenderer,
    asset_preview: ViewportRenderer,
    game_view: ViewportRenderer,
    viewport_requests: u8,
    background_capture_requests: u8,
    asset_preview_requests: u8,
    game_view_requests: u8,
    /// Whether the frontend has reported the Viewport's and the Asset
    /// Preview's sizes yet. The editor 2D camera frames a world from the size
    /// of its first render, so neither draws one before then.
    viewport_measured: bool,
    asset_preview_measured: bool,
    /// Whether the Game View knows the size it draws at, measured or fixed
    /// by its profile. Before then a frame would be drawn and shown at
    /// whatever size the renderer last had, spending its frame requests.
    game_view_measured: bool,
    active_viewport_preview: Option<ViewportPreviewKey>,
    active_asset_preview: Option<ViewportPreviewKey>,
    timeline_scrub: TimelineScrubState,
    /// The generation of the running world the Viewport last drew, so it
    /// draws a world it has drawn only once, and shown again draws what
    /// changed while it was hidden.
    viewport_play_generation: Option<u64>,
    /// The loaded editor code's gizmo drawers, run for each edit-mode frame
    /// the Viewport renders.
    extension_gizmos: Option<gizmos::ExtensionGizmos>,
    #[cfg(feature = "editor-package-acacia-tweening")]
    tween_preview_active: bool,
}

impl RenderCoordinator {
    pub fn new(renderers: VisibleRenderers, initial_requests: u8) -> Self {
        let VisibleRenderers {
            viewport,
            asset_preview,
            game_view,
        } = renderers;
        Self {
            state: Rc::new(RefCell::new(Some(RenderState {
                last_tick: Instant::now(),
                viewport,
                asset_preview,
                game_view,
                viewport_requests: initial_requests,
                background_capture_requests: 0,
                asset_preview_requests: initial_requests,
                game_view_requests: initial_requests,
                viewport_measured: false,
                asset_preview_measured: false,
                game_view_measured: false,
                active_viewport_preview: None,
                active_asset_preview: None,
                timeline_scrub: TimelineScrubState::default(),
                viewport_play_generation: None,
                extension_gizmos: None,
                #[cfg(feature = "editor-package-acacia-tweening")]
                tween_preview_active: false,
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

    pub fn shutdown(&self) {
        drop(self.state.borrow_mut().take());
    }

    #[cfg(feature = "editor-package-acacia-rendering3d")]
    pub(crate) fn request_reflection_bakes(
        &self,
    ) -> Result<Vec<(uuid::Uuid, acacia_material::ReflectionBakeTicket)>, String> {
        self.state_mut().viewport.request_reflection_bakes()
    }

    #[cfg(feature = "editor-package-acacia-rendering3d")]
    pub(crate) fn lighting_status(
        &self,
        profile: &acacia_light3d::LightingBakeProfile,
        node: &str,
    ) -> String {
        self.state().viewport.lighting_status(profile, node)
    }

    #[cfg(feature = "editor-package-acacia-rendering3d")]
    pub fn update_lighting_guides(
        &self,
        profile: acacia_light3d::LightingBakeProfile,
        density: bool,
    ) {
        let changed = self
            .state_mut()
            .viewport
            .set_lighting_guide_view(profile, density);
        if changed {
            self.request_viewport(2);
        }
    }

    #[cfg(feature = "editor-package-acacia-rendering3d")]
    pub(crate) fn request_reflection_bake_frame(&self) {
        self.state_mut().background_capture_requests = 2;
    }

    pub fn frame_viewport_selection(&self) -> bool {
        self.state_mut().viewport.frame_selected()
    }

    pub fn selected_viewport_node_id(&self) -> Option<String> {
        self.state().viewport.selected_node_id().map(str::to_string)
    }

    pub fn frame_viewport_node(&self, node_id: &str) -> bool {
        self.state_mut().viewport.frame_node(node_id)
    }

    /// Frame node `node_id` by `bounds` in its own space.
    pub fn frame_viewport_node_bounds(&self, node_id: &str, bounds: ComponentFrameBounds) -> bool {
        self.state_mut().viewport.frame_node_bounds(
            node_id,
            glam::Vec3::from_array(bounds.center),
            glam::Vec3::from_array(bounds.extents),
        )
    }

    pub fn frame_viewport_origin(&self) {
        self.state_mut().viewport.frame_origin();
    }

    pub fn viewport_view_state(&self) -> (ViewportViewMode, bool) {
        let state = self.state();
        (
            state.viewport.view_mode(),
            state.viewport.navigation_overlay_visible(),
        )
    }

    pub fn follows_game_camera_effects(&self) -> bool {
        self.state().viewport.follows_game_camera_effects()
    }

    pub fn set_follow_game_camera_effects(&self, enabled: bool) {
        self.state_mut()
            .viewport
            .set_follow_game_camera_effects(enabled);
    }

    pub fn set_viewport_view_mode(&self, mode: ViewportViewMode) {
        self.state_mut().viewport.set_view_mode(mode);
    }

    pub fn set_navigation_overlay_visible(&self, visible: bool) {
        self.state_mut()
            .viewport
            .set_navigation_overlay_visible(visible);
    }

    pub fn begin_gizmo_drag(&self, x: f64, y: f64, start: TransformValues) -> bool {
        self.state_mut().viewport.try_begin_gizmo_drag(x, y, start)
    }

    pub fn pick_viewport_node(&self, x: f32, y: f32) -> Option<String> {
        self.state().viewport.pick_node_at(x, y)
    }

    pub fn end_gizmo_drag(&self) {
        self.state_mut().viewport.end_gizmo_drag();
    }

    pub fn update_gizmo_drag(&self, x: f64, y: f64) -> (Option<TransformValues>, Option<String>) {
        let state = self.state();
        (
            state.viewport.gizmo_drag_to(x, y),
            state.viewport.selected_node_id().map(str::to_string),
        )
    }

    pub fn orbit_viewport(&self, dx: f32, dy: f32) {
        self.state_mut().viewport.orbit_view(dx, dy);
    }

    #[cfg(all(
        feature = "editor-package-acacia-animation3d",
        feature = "editor-package-acacia-rendering3d"
    ))]
    pub fn orbit_asset_preview(&self, dx: f32, dy: f32) {
        self.state_mut().asset_preview.orbit_view(dx, dy);
        self.request_asset_preview(VIEWPORT_SINGLE_FRAME_REQUEST);
    }

    pub fn pan_viewport(&self, dx: f32, dy: f32) {
        self.state_mut().viewport.pan_view(dx, dy);
    }

    pub fn look_viewport(&self, dx: f32, dy: f32) {
        self.state_mut().viewport.look_view(dx, dy);
    }

    pub fn zoom_viewport(&self, delta: f32) {
        self.state_mut().viewport.zoom_view(delta);
    }

    pub fn viewport_drop_position(&self, x: f32, y: f32) -> [f32; 3] {
        self.state().viewport.drop_position_at(x, y)
    }

    /// The world ray (origin, direction) under render-buffer pixel `(x, y)`
    /// of the world viewport.
    pub fn viewport_ray(&self, x: f32, y: f32) -> ([f32; 3], [f32; 3]) {
        self.state().viewport.ray_at(x, y)
    }

    /// The world ray through render-buffer pixel `(x, y)` of the asset preview.
    pub fn asset_preview_ray(&self, x: f32, y: f32) -> ([f32; 3], [f32; 3]) {
        self.state().asset_preview.ray_at(x, y)
    }

    /// The render-buffer pixel of the asset preview a world point draws at.
    pub fn asset_preview_screen_point(&self, world: [f32; 3]) -> Option<[i32; 2]> {
        self.state().asset_preview.screen_point(world)
    }

    /// Whether the world viewport has a frame to draw.
    pub fn viewport_frame_requested(&self) -> bool {
        self.state().viewport_requests > 0
    }

    /// The view the world viewport's next frame shows, for the active tool
    /// to draw for.
    pub fn viewport_tool_view(&self) -> ToolView {
        self.state().viewport.tool_view()
    }

    pub fn set_viewport_tool_shapes(&self, shapes: Vec<ToolShape>) {
        self.state_mut().viewport.set_tool_shapes(shapes);
    }

    pub fn pick_asset_preview_element(&self, normalized: [f32; 2]) -> Option<String> {
        #[cfg(all(
            feature = "editor-package-acacia-ui",
            feature = "editor-package-acacia-rendering3d"
        ))]
        return self
            .state()
            .asset_preview
            .ui_document_element_at_normalized(normalized);
        #[cfg(not(all(
            feature = "editor-package-acacia-ui",
            feature = "editor-package-acacia-rendering3d"
        )))]
        {
            let _ = normalized;
            None
        }
    }

    pub fn asset_preview_size(&self) -> (u32, u32) {
        let state = self.state();
        (state.asset_preview.width(), state.asset_preview.height())
    }

    pub fn profiler_snapshot(&self, selected: Option<u64>) -> ProfilerSnapshot {
        self.state().viewport.profiler_snapshot(selected)
    }

    pub fn request_viewport(&self, frames: u8) {
        request_frames(&mut self.state_mut().viewport_requests, frames);
    }

    /// Replace the gizmo drawers the Viewport runs; the next frame draws
    /// with them. A coordinator already shut down keeps none.
    pub fn set_extension_gizmos(&self, gizmos: Option<gizmos::ExtensionGizmos>) {
        let mut state = self.state.borrow_mut();
        let Some(state) = state.as_mut() else {
            return;
        };
        state.extension_gizmos = gizmos;
        state.viewport.set_extension_gizmos(Vec::new(), Vec::new());
        request_frames(&mut state.viewport_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
    }

    pub fn request_asset_preview(&self, frames: u8) {
        request_frames(&mut self.state_mut().asset_preview_requests, frames);
    }

    pub fn request_game_view(&self, frames: u8) {
        request_frames(&mut self.state_mut().game_view_requests, frames);
    }

    pub fn invalidate_asset_preview(&self) {
        self.state_mut().active_asset_preview = None;
    }

    pub fn timeline_scrub_active(&self) -> bool {
        self.state().timeline_scrub.is_active()
    }

    pub fn reload_authoring_world(&self, world: &NodeFile) -> Result<(), String> {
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
        request_frames(&mut state.viewport_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
        request_frames(
            &mut state.game_view_requests,
            VIEWPORT_SETTLE_FRAME_REQUESTS,
        );
        Ok(())
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    fn preview_timeline_world(&self, world: &NodeFile) -> bool {
        let mut state = self.state_mut();
        let viewport_loaded = state.viewport.reload_world(world).is_ok();
        if viewport_loaded {
            request_frames(&mut state.viewport_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
        }
        let game_view_loaded = state.game_view.reload_runtime_world(world).is_ok();
        if game_view_loaded {
            request_frames(
                &mut state.game_view_requests,
                VIEWPORT_SETTLE_FRAME_REQUESTS,
            );
        }
        if viewport_loaded || game_view_loaded {
            state.timeline_scrub.begin();
        }
        viewport_loaded || game_view_loaded
    }

    pub fn clear_timeline_scrub(&self) {
        #[cfg(feature = "editor-package-acacia-tweening")]
        self.end_tween_preview();
        self.state_mut().timeline_scrub.end();
    }

    pub fn refresh_imported_assets(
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

    pub fn reset_asset_preview_and_request_all(&self, frames: u8) {
        let mut state = self.state_mut();
        state.active_asset_preview = None;
        request_frames(&mut state.viewport_requests, frames);
        request_frames(&mut state.asset_preview_requests, frames);
        request_frames(&mut state.game_view_requests, frames);
    }

    pub fn execute_viewport_command(&self, command: &str) -> CommandResult {
        self.state_mut().viewport.execute_command(command)
    }

    pub fn set_profiling_enabled(&self, enabled: bool) {
        self.state_mut().viewport.set_profiling_enabled(enabled);
    }

    pub fn profiling_enabled(&self) -> bool {
        self.state().viewport.profiling_enabled()
    }

    pub fn trace_snapshot(&self) -> String {
        self.state().viewport.export_trace()
    }

    pub fn set_viewport_tool(&self, tool: &ToolId) {
        crate::viewport_input::apply_active_tool(&mut self.state_mut().viewport, tool)
    }

    pub fn set_viewport_selection(&self, selection: Option<String>) {
        self.state_mut().viewport.set_selection(selection);
    }

    /// Apply a stepped frame to the scene view. It shows what it can, and the
    /// error names what it could not. The Game View shows the frames the
    /// session draws, so the frame does not reach it.
    pub fn apply_play_snapshot(&self, frame: &PlayFrame) -> Result<(), String> {
        let mut state = self.state_mut();
        let applied = state
            .viewport
            .apply_runtime_snapshot(&frame.live, &frame.ui_canvases)
            .map_err(|error| format!("step viewport snapshot apply failed: {error}"));
        state.viewport_play_generation = Some(frame.generation);
        request_frames(&mut state.viewport_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        applied
    }

    /// Load the world Play enters with into the scene view, which shows the
    /// running world over it.
    pub fn seed_play_world(&self, world: &NodeFile) -> Result<(), String> {
        let mut state = self.state_mut();
        state
            .viewport
            .reload_world(world)
            .map_err(|error| format!("enter-play viewport seed failed: {error}"))?;
        state.viewport_play_generation = None;
        request_frames(&mut state.viewport_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        Ok(())
    }

    pub fn restore_play_world(&self, world: &NodeFile) -> Result<(), String> {
        let mut state = self.state_mut();
        state
            .viewport
            .reload_world(world)
            .map_err(|error| format!("exit-play reload failed: {error}"))?;
        state
            .game_view
            .reload_runtime_world(world)
            .map_err(|error| format!("exit-play game view reload failed: {error}"))?;
        state.viewport_play_generation = None;
        request_frames(&mut state.viewport_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
        request_frames(
            &mut state.game_view_requests,
            VIEWPORT_SETTLE_FRAME_REQUESTS,
        );
        Ok(())
    }

    #[cfg(feature = "editor-package-acacia-timeline")]
    fn render_timeline_frame(&self, world: &NodeFile) -> Result<(Vec<u8>, u32, u32), String> {
        let mut state = self.state_mut();
        state.viewport.reload_world(world)?;
        state.timeline_scrub.begin();
        let capture = state
            .viewport
            .capture_frame(ViewportSurfaceKind::EditorWorld, CAPTURE_TIMEOUT);
        let width = state.viewport.width();
        let height = state.viewport.height();
        request_frames(&mut state.viewport_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
        capture.map(|bytes| (bytes, width, height))
    }

    pub fn capture_viewport(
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
        let capture = renderer.capture_frame(ViewportSurfaceKind::EditorWorld, CAPTURE_TIMEOUT);
        let captured_size = (renderer.width(), renderer.height());
        if resized_for_capture {
            renderer.resize_display(original_size.0, original_size.1, original_scale);
        }
        capture.map(|bytes| (bytes, captured_size.0, captured_size.1))
    }

    pub fn set_game_view_profile(
        &self,
        session: &mut acacia_editor::session::EditorSession,
        index: i32,
    ) -> bool {
        if session.set_game_view_profile(index).is_err() {
            return false;
        }
        self.request_game_view(VIEWPORT_SETTLE_FRAME_REQUESTS);
        self.request_viewport(VIEWPORT_SETTLE_FRAME_REQUESTS);
        true
    }

    pub fn game_view_size(&self) -> (u32, u32) {
        let state = self.state();
        (state.game_view.width(), state.game_view.height())
    }

    /// The size, in pixels, of the frame the Game View shows: the size Play
    /// draws at while it runs, and the size the editor draws at otherwise.
    pub fn game_view_frame_size(&self, session: &EditorSession) -> (u32, u32) {
        if session.play_session_state().is_active() {
            let viewport = session.play_viewport();
            return (viewport.width, viewport.height);
        }
        self.game_view_size()
    }

    pub fn viewport_size(&self) -> (u32, u32) {
        let state = self.state();
        (state.viewport.width(), state.viewport.height())
    }

    /// Draw the authored `world` as the Game View shows it outside Play.
    pub fn capture_game_view(
        &self,
        width: Option<u32>,
        height: Option<u32>,
        world: &NodeFile,
    ) -> Result<(Vec<u8>, u32, u32), String> {
        let mut state = self.state_mut();
        let renderer = &mut state.game_view;
        let original_size = (renderer.width(), renderer.height());
        let original_scale = renderer.scale_factor();
        let resized_for_capture = width.is_some() && height.is_some();
        if let (Some(width), Some(height)) = (width, height) {
            renderer.resize(width.clamp(1, 4096), height.clamp(1, 4096));
        }
        let load_result = renderer
            .reload_runtime_world(world)
            .map_err(|error| format!("game view reload failed: {error}"));
        if let Err(error) = load_result {
            if resized_for_capture {
                renderer.resize_display(original_size.0, original_size.1, original_scale);
            }
            return Err(error);
        }
        let capture = renderer.capture_frame(ViewportSurfaceKind::RuntimeGameView, CAPTURE_TIMEOUT);
        let captured_size = (renderer.width(), renderer.height());
        if resized_for_capture {
            renderer.resize_display(original_size.0, original_size.1, original_scale);
        }
        capture.map(|bytes| (bytes, captured_size.0, captured_size.1))
    }
}

#[cfg(all(test, feature = "editor-package-acacia-rendering3d"))]
#[path = "tests/play_snapshot.rs"]
mod play_snapshot_tests;
