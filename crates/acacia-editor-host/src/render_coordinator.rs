use std::cell::{Ref, RefCell, RefMut};
use std::rc::Rc;
use std::time::{Duration, Instant};

use acacia_console::CommandResult;
use acacia_core::AssetId;
use acacia_editor::session::{EditorSession, PlayFrame};
use acacia_editor::state::ToolId;
use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_node::NodeFile;
use acacia_profiler::{ProfilerSnapshot, ProfilerTarget};

use crate::viewport_contract::ImportedAssetRefresh;
use crate::world_view::{ToolHandleOverlayVisual, WorldView};
use acacia_editor_protocol::viewport::{ToolHandle, ToolShape, ToolView};
use acacia_gizmos::GizmoCameraView;

use crate::game_view_metrics::RenderBufferMetrics;
use crate::viewport_preview_key::ViewportPreviewKey;

/// How long a capture request waits for its assets, frame and readback.
#[cfg(not(any(test, feature = "test-support")))]
const CAPTURE_TIMEOUT: Duration = Duration::from_secs(2);
#[cfg(any(test, feature = "test-support"))]
const CAPTURE_TIMEOUT: Duration = acacia_editor_test_support::world_view::TEST_CAPTURE_TIMEOUT;

/// What a request that needs the World View answers when the editor links
/// none.
pub const NO_WORLD_VIEW: &str = "the editor links no World View";

pub struct VisibleRenderers {
    pub viewport: Box<dyn WorldView>,
    pub asset_preview: Box<dyn WorldView>,
    pub game_view: Box<dyn WorldView>,
}

mod error;
pub use error::RenderCoordinatorError;
pub mod gizmos;
mod navigation;
pub mod readback;
pub mod refresh;
mod requests;
pub use requests::{
    VIEWPORT_SETTLE_FRAME_REQUESTS, VIEWPORT_SINGLE_FRAME_REQUEST, consume_frame_request, editor_surface_should_render,
    request_frames, viewport_needs_startup_render,
};
mod shown_worlds;
use shown_worlds::ShownWorlds;
pub mod surfaces;
pub mod tick;
pub(crate) mod timeline;
pub use timeline::{TIMELINE_PACKAGE, TimelineScrubEnd, TimelineScrubUpdate};
mod frame_preview;

#[derive(Debug, Default, PartialEq, Eq)]
pub struct TimelineScrubState {
    active: bool,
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
    /// The World Views the surfaces draw with; none when the editor links
    /// no World View, and every surface then draws nothing.
    views: Option<VisibleRenderers>,
    viewport_requests: u8,
    background_capture_requests: u8,
    asset_preview_requests: u8,
    game_view_requests: u8,
    /// The frames asked of each surface as the last drive left them, for
    /// telling whether more were asked since.
    driven_requests: [u8; 4],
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
    shown: ShownWorlds,
    timeline_scrub: TimelineScrubState,
    /// The generation of the running world the Viewport last drew, so it
    /// draws a world it has drawn only once, and shown again draws what
    /// changed while it was hidden.
    viewport_play_generation: Option<u64>,
    /// The loaded editor code's gizmo drawers, run for each edit-mode frame
    /// the Viewport renders.
    extension_gizmos: Option<gizmos::ExtensionGizmos>,
    /// Whether a package editor's frame override draws the scene and game
    /// views, such as a sampled tween.
    frame_preview_active: bool,
}

impl RenderState {
    /// The frames asked of each surface.
    fn requests(&self) -> [u8; 4] {
        [
            self.viewport_requests,
            self.background_capture_requests,
            self.asset_preview_requests,
            self.game_view_requests,
        ]
    }
}

impl RenderCoordinator {
    pub fn new(views: Option<VisibleRenderers>, initial_requests: u8) -> Self {
        Self {
            state: Rc::new(RefCell::new(Some(RenderState {
                last_tick: Instant::now(),
                views,
                viewport_requests: initial_requests,
                background_capture_requests: 0,
                asset_preview_requests: initial_requests,
                game_view_requests: initial_requests,
                driven_requests: [0; 4],
                viewport_measured: false,
                asset_preview_measured: false,
                game_view_measured: false,
                active_viewport_preview: None,
                active_asset_preview: None,
                shown: ShownWorlds::default(),
                timeline_scrub: TimelineScrubState::default(),
                viewport_play_generation: None,
                extension_gizmos: None,
                frame_preview_active: false,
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

    /// What `f` answers from the World Views, or the default when the editor
    /// links none.
    fn views<R: Default>(&self, f: impl FnOnce(&VisibleRenderers) -> R) -> R {
        self.state().views.as_ref().map(f).unwrap_or_default()
    }

    /// What `f` answers from the World Views it may change, or the default
    /// when the editor links none.
    fn views_mut<R: Default>(&self, f: impl FnOnce(&mut VisibleRenderers) -> R) -> R {
        self.state_mut().views.as_mut().map(f).unwrap_or_default()
    }

    /// The World Views the coordinator schedules, for tests that look into
    /// them.
    #[cfg(test)]
    pub(crate) fn test_views(&self) -> Ref<'_, VisibleRenderers> {
        Ref::map(self.state(), |state| {
            state.views.as_ref().expect("the editor links a World View")
        })
    }

    #[cfg(test)]
    pub(crate) fn test_views_mut(&self) -> RefMut<'_, VisibleRenderers> {
        RefMut::map(self.state_mut(), |state| {
            state.views.as_mut().expect("the editor links a World View")
        })
    }

    pub fn shutdown(&self) {
        drop(self.state.borrow_mut().take());
    }

    /// What `f` answers from the Viewport's World View, or `None` when the
    /// editor links no World View.
    pub fn with_viewport<R>(&self, f: impl FnOnce(&mut dyn WorldView) -> R) -> Option<R> {
        let mut state = self.state_mut();
        // `f` may change anything the view's world holds.
        state.shown.viewport = None;
        state.views.as_mut().map(|views| f(&mut *views.viewport))
    }

    /// What `f` answers from a shared reference to the Viewport's World View,
    /// or `None` when the editor links no World View.
    pub fn with_viewport_ref<R>(&self, f: impl FnOnce(&dyn WorldView) -> R) -> Option<R> {
        self.state().views.as_ref().map(|views| f(&*views.viewport))
    }

    /// Keep the Viewport drawing while a background job captures with it,
    /// though nothing shows the frames.
    pub fn request_background_capture(&self) {
        self.state_mut().background_capture_requests = 2;
    }

    /// Whether the world viewport has a frame to draw.
    pub fn viewport_frame_requested(&self) -> bool {
        self.state().viewport_requests > 0
    }

    /// Whether frames were asked of a surface since the surfaces were last
    /// driven, which the next drive may have to render. Frames a drive left
    /// unrendered wait for what kept it from rendering them, such as a hidden
    /// panel, and nothing is due for those.
    pub(crate) fn frames_asked_since_drive(&self) -> bool {
        let state = self.state();
        state.requests() != state.driven_requests
    }

    /// The view the world viewport's next frame shows, for the active tool
    /// to draw for.
    pub fn viewport_tool_view(&self) -> ToolView {
        match self.state().views.as_ref() {
            Some(views) => views.viewport.tool_view(),
            None => ToolView {
                view_projection: glam::Mat4::IDENTITY.to_cols_array(),
                size: [1.0, 1.0],
            },
        }
    }

    pub fn set_viewport_tool_shapes(&self, shapes: Vec<ToolShape>) {
        self.views_mut(|views| views.viewport.set_tool_shapes(shapes));
    }

    pub fn set_viewport_tool_handles(&self, handles: Vec<ToolHandle>, visual: ToolHandleOverlayVisual) {
        self.views_mut(|views| views.viewport.set_tool_handles(handles, visual));
    }

    pub fn viewport_tool_camera_view(&self) -> GizmoCameraView {
        match self.state().views.as_ref() {
            Some(views) => views.viewport.tool_camera_view(),
            None => GizmoCameraView::perspective(
                glam::Vec3::new(0.0, 0.0, 10.0),
                glam::Vec3::ZERO,
                glam::Vec3::Y,
                core::f32::consts::FRAC_PI_3,
                glam::Vec2::ONE,
                0.1,
                200.0,
            ),
        }
    }

    pub fn viewport_pixel_snap_2d_step(&self, enabled: bool) -> Option<f32> {
        self.views(|views| views.viewport.pixel_snap_2d_step(enabled))
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn viewport_world_to_screen(&self, world: glam::Vec3) -> Option<[f32; 2]> {
        self.viewport_tool_camera_view()
            .world_to_screen(world)
            .map(|p| p.to_array())
    }

    pub fn pick_asset_preview_element(&self, normalized: [f32; 2]) -> Option<String> {
        self.views(|views| views.asset_preview.ui_document_element_at_normalized(normalized))
    }

    pub fn asset_preview_size(&self) -> (u32, u32) {
        self.surface_size(|views| &*views.asset_preview)
    }

    /// The size of the surface `view` picks, 1 by 1 when the editor links no
    /// World View.
    fn surface_size(&self, view: impl FnOnce(&VisibleRenderers) -> &dyn WorldView) -> (u32, u32) {
        match self.state().views.as_ref().map(view) {
            Some(view) => (view.width(), view.height()),
            None => (1, 1),
        }
    }

    pub fn profiler_snapshot(&self, selected: Option<u64>) -> ProfilerSnapshot {
        match self.state().views.as_ref() {
            Some(views) => views.viewport.profiler_snapshot(selected),
            None => ProfilerSnapshot {
                target: ProfilerTarget::EditorViewport,
                summaries: Vec::new(),
                selected_frame: None,
            },
        }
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
        if let Some(views) = state.views.as_mut() {
            views.viewport.set_extension_gizmos(Vec::new());
        }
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

    pub fn reload_authoring_world(&self, world: &NodeFile) -> Result<(), RenderCoordinatorError> {
        let mut state = self.state_mut();
        let state = &mut *state;
        state.shown = ShownWorlds::default();
        let Some(views) = state.views.as_mut() else {
            return Ok(());
        };
        let viewport_reload = views.viewport.reload_world(world).map(|()| {
            state.active_viewport_preview = Some(ViewportPreviewKey::World);
        });
        // The surfaces are independent. Keep Game View current even when the
        // authoring viewport rejected this reload, then report the first error.
        let game_view_reload = views.game_view.reload_runtime_world(world);
        if let Err(error) = viewport_reload {
            return Err(RenderCoordinatorError::ReflectReload(error));
        }
        if let Err(error) = game_view_reload {
            return Err(RenderCoordinatorError::ReflectGameViewReload(error));
        }
        request_frames(&mut state.viewport_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
        request_frames(&mut state.game_view_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
        Ok(())
    }

    fn preview_world(&self, world: &NodeFile) -> bool {
        let mut state = self.state_mut();
        let state = &mut *state;
        state.shown = ShownWorlds::default();
        let Some(views) = state.views.as_mut() else {
            return false;
        };
        let viewport_loaded = views.viewport.reload_world(world).is_ok();
        if viewport_loaded {
            request_frames(&mut state.viewport_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
        }
        let game_view_loaded = views.game_view.reload_runtime_world(world).is_ok();
        if game_view_loaded {
            request_frames(&mut state.game_view_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
        }
        if viewport_loaded || game_view_loaded {
            state.timeline_scrub.begin();
        }
        viewport_loaded || game_view_loaded
    }

    pub fn clear_timeline_scrub(&self) {
        self.end_frame_preview();
        self.state_mut().timeline_scrub.end();
    }

    pub fn refresh_imported_assets(
        &self,
        changed: &[AssetId],
        removed: &[AssetId],
    ) -> Result<(), RenderCoordinatorError> {
        let mut state = self.state_mut();
        state.shown = ShownWorlds::default();
        let Some(views) = state.views.as_mut() else {
            return Ok(());
        };
        let _: ImportedAssetRefresh = views.viewport.refresh_imported_assets(changed, removed)?;
        views.asset_preview.refresh_imported_assets(changed, removed)?;
        views.game_view.refresh_imported_assets(changed, removed)?;
        Ok(())
    }

    /// The loads of imported outputs the views failed to decode since the
    /// last call, for the editor to import them again from source.
    pub fn take_failed_loads(&self) -> Vec<acacia_asset::FailedLoad> {
        self.views_mut(|views| {
            let mut failed = views.viewport.take_failed_loads();
            failed.extend(views.asset_preview.take_failed_loads());
            failed.extend(views.game_view.take_failed_loads());
            failed
        })
    }

    /// Diagnostics recorded by visible World Views whose custom render pipeline
    /// override failed and fell back to default camera rendering.
    pub fn take_render_pipeline_diagnostics(&self) -> Vec<String> {
        self.views_mut(|views| {
            let mut diagnostics = views.viewport.take_render_pipeline_diagnostics();
            diagnostics.extend(views.asset_preview.take_render_pipeline_diagnostics());
            diagnostics.extend(views.game_view.take_render_pipeline_diagnostics());
            diagnostics
        })
    }

    pub fn reset_asset_preview_and_request_all(&self, frames: u8) {
        let mut state = self.state_mut();
        state.active_asset_preview = None;
        request_frames(&mut state.viewport_requests, frames);
        request_frames(&mut state.asset_preview_requests, frames);
        request_frames(&mut state.game_view_requests, frames);
    }

    pub fn execute_viewport_command(&self, command: &str) -> CommandResult {
        let mut state = self.state_mut();
        // A command may change anything the viewport's world holds.
        state.shown.viewport = None;
        match state.views.as_mut() {
            Some(views) => views.viewport.execute_command(command),
            None => CommandResult::Error(NO_WORLD_VIEW.to_string()),
        }
    }

    pub fn set_profiling_enabled(&self, enabled: bool) {
        self.views_mut(|views| {
            views.viewport.set_profiling_enabled(enabled);
            if let Some(world) = views.viewport.world_mut()
                && let Some(mut config) = world.get_resource_mut::<acacia_app::ProfilerConfigRes>()
            {
                config.0.enabled = enabled;
            }
        });
    }

    pub fn profiling_enabled(&self) -> bool {
        self.views(|views| views.viewport.profiling_enabled())
    }

    pub fn profiler_config(&self) -> acacia_profiler::ProfilerConfig {
        self.views(|views| {
            views
                .viewport
                .world()
                .and_then(|world| world.get_resource::<acacia_app::ProfilerConfigRes>())
                .map(|res| res.0.clone())
                .unwrap_or_else(|| acacia_profiler::ProfilerConfig {
                    enabled: views.viewport.profiling_enabled(),
                    ..acacia_profiler::ProfilerConfig::default()
                })
        })
    }

    pub fn set_profiler_config(&self, mut config: acacia_profiler::ProfilerConfig) {
        config.ring_buffer_capacity = config.ring_buffer_capacity.max(1);
        self.views_mut(|views| {
            views.viewport.set_profiling_enabled(config.enabled);
            if let Some(world) = views.viewport.world_mut() {
                let prev_capacity = world
                    .get_resource::<acacia_app::ProfilerConfigRes>()
                    .map(|res| res.0.ring_buffer_capacity);
                if let Some(mut res) = world.get_resource_mut::<acacia_app::ProfilerConfigRes>() {
                    res.0 = config.clone();
                }
                if prev_capacity.is_some_and(|prev| prev != config.ring_buffer_capacity)
                    && let Some(mut state) = world.get_resource_mut::<acacia_app::ProfilerStateRes>()
                {
                    let kept: Vec<_> = state.0.frames().iter().cloned().collect();
                    let mut resized =
                        acacia_profiler::ProfilerState::with_target(config.ring_buffer_capacity, state.0.target());
                    for record in kept {
                        resized.push(record);
                    }
                    state.0 = resized;
                }
            }
        });
    }

    pub fn set_profiler_gpu_enabled(&self, enabled: bool) {
        let mut config = self.profiler_config();
        config.gpu_profiling = enabled;
        self.set_profiler_config(config);
    }

    pub fn set_profiler_detail_level(&self, level: acacia_profiler::ProfilerDetailLevel) {
        let mut config = self.profiler_config();
        config.detail_level = level;
        self.set_profiler_config(config);
    }

    pub fn clear_profiler(&self) {
        self.views_mut(|views| {
            if let Some(world) = views.viewport.world_mut()
                && let Some(mut state) = world.get_resource_mut::<acacia_app::ProfilerStateRes>()
            {
                state.0.clear();
            }
        });
    }

    pub fn profiler_frame(&self, frame_id: u64) -> Option<acacia_profiler::ProfilerFrame> {
        self.views(|views| {
            let world = views.viewport.world()?;
            let state = world.get_resource::<acacia_app::ProfilerStateRes>()?;
            state.0.get(frame_id).cloned()
        })
    }

    pub fn profiler_frames(&self, start_frame: u64, end_frame: u64) -> Vec<acacia_profiler::ProfilerFrame> {
        if start_frame > end_frame {
            return Vec::new();
        }
        self.views(|views| {
            let Some(world) = views.viewport.world() else {
                return Vec::new();
            };
            let Some(state) = world.get_resource::<acacia_app::ProfilerStateRes>() else {
                return Vec::new();
            };
            state
                .0
                .frames_in_range(acacia_profiler::ProfilerFrameRange { start_frame, end_frame })
                .into_iter()
                .cloned()
                .collect()
        })
    }

    /// Most recently captured viewport profiler frame number, if any.
    pub fn latest_profiler_frame_number(&self) -> Option<u64> {
        self.views(|views| {
            if let Some(world) = views.viewport.world()
                && let Some(state) = world.get_resource::<acacia_app::ProfilerStateRes>()
            {
                return state.0.latest().map(|frame| frame.frame_number);
            }
            views
                .viewport
                .profiler_snapshot(None)
                .summaries
                .last()
                .map(|summary| summary.frame_number)
        })
    }

    /// Viewport profiler frames captured after `last_seen`, oldest first,
    /// together with the updated cursor. Resets to `None` when the ring buffer
    /// is empty, and emits all buffered frames when the counter restarted below
    /// `last_seen`.
    pub fn profiler_frames_after(&self, last_seen: Option<u64>) -> (Option<u64>, Vec<acacia_profiler::ProfilerFrame>) {
        self.views(|views| {
            if let Some(world) = views.viewport.world()
                && let Some(state) = world.get_resource::<acacia_app::ProfilerStateRes>()
            {
                let Some(newest) = state.0.latest().map(|frame| frame.frame_number) else {
                    return (None, Vec::new());
                };
                if last_seen == Some(newest) {
                    return (Some(newest), Vec::new());
                }
                let frames = match last_seen {
                    Some(last) if newest > last => state
                        .0
                        .frames()
                        .iter()
                        .filter(|frame| frame.frame_number > last)
                        .cloned()
                        .collect(),
                    _ => state.0.frames().iter().cloned().collect(),
                };
                return (Some(newest), frames);
            }
            let snapshot = views.viewport.profiler_snapshot(None);
            let Some(newest) = snapshot.summaries.last().map(|summary| summary.frame_number) else {
                return (None, Vec::new());
            };
            if last_seen == Some(newest) {
                return (Some(newest), Vec::new());
            }
            let frames = snapshot
                .selected_frame
                .filter(|frame| frame.frame_number == newest)
                .into_iter()
                .collect();
            (Some(newest), frames)
        })
    }

    fn trace_snapshot(&self) -> String {
        self.views(|views| views.viewport.export_trace())
    }

    pub fn export_trace_range(&self, start_frame: u64, end_frame: u64) -> String {
        if start_frame == 0 && end_frame == u64::MAX {
            return self.trace_snapshot();
        }
        if start_frame > end_frame {
            return "[]".to_owned();
        }
        self.views(|views| {
            let Some(world) = views.viewport.world() else {
                return views.viewport.export_trace();
            };
            let Some(state) = world.get_resource::<acacia_app::ProfilerStateRes>() else {
                return views.viewport.export_trace();
            };
            let range = acacia_profiler::ProfilerFrameRange { start_frame, end_frame };
            acacia_profiler::trace_export::export_chrome_trace(state.0.frames_in_range(range))
        })
    }

    pub fn set_viewport_tool(&self, tool: &ToolId) {
        self.views_mut(|views| crate::viewport_input::apply_active_tool(&mut *views.viewport, tool))
    }

    /// Mirror `nodes` into the viewport, in selection order with the active
    /// node last.
    pub fn set_viewport_selection(&self, nodes: &[String]) {
        self.views_mut(|views| views.viewport.set_selection(nodes));
    }

    /// Apply a stepped frame to the scene view. It shows what it can, and the
    /// error names what it could not. The Game View shows the frames the
    /// session draws, so the frame does not reach it.
    pub fn apply_play_snapshot(&self, frame: &PlayFrame) -> Result<(), RenderCoordinatorError> {
        let mut state = self.state_mut();
        state.shown.viewport = None;
        let applied = match state.views.as_mut() {
            Some(views) => views
                .viewport
                .apply_runtime_snapshot(&frame.live, &frame.ui_canvases)
                .map_err(RenderCoordinatorError::ApplyPlaySnapshot),
            None => Ok(()),
        };
        state.viewport_play_generation = Some(frame.generation);
        request_frames(&mut state.viewport_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        applied
    }

    /// Load the world Play enters with into the scene view, which shows the
    /// running world over it.
    pub fn seed_play_world(&self, world: &NodeFile) -> Result<(), RenderCoordinatorError> {
        let mut state = self.state_mut();
        state.shown.viewport = None;
        if let Some(views) = state.views.as_mut() {
            views
                .viewport
                .reload_world(world)
                .map_err(RenderCoordinatorError::SeedPlayWorld)?;
        }
        state.viewport_play_generation = None;
        request_frames(&mut state.viewport_requests, VIEWPORT_SINGLE_FRAME_REQUEST);
        Ok(())
    }

    pub fn restore_play_world(&self, world: &NodeFile) -> Result<(), RenderCoordinatorError> {
        let mut state = self.state_mut();
        state.shown = ShownWorlds::default();
        if let Some(views) = state.views.as_mut() {
            views
                .viewport
                .reload_world(world)
                .map_err(RenderCoordinatorError::RestorePlayViewport)?;
            views
                .game_view
                .reload_runtime_world(world)
                .map_err(RenderCoordinatorError::RestorePlayGameView)?;
        }
        state.viewport_play_generation = None;
        request_frames(&mut state.viewport_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
        request_frames(&mut state.game_view_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
        Ok(())
    }

    fn render_preview_frame(&self, world: &NodeFile) -> Result<(Vec<u8>, u32, u32), RenderCoordinatorError> {
        let mut state = self.state_mut();
        let state = &mut *state;
        state.shown.viewport = None;
        let viewport = &mut state
            .views
            .as_mut()
            .ok_or(RenderCoordinatorError::Unavailable)?
            .viewport;
        viewport.reload_world(world)?;
        state.timeline_scrub.begin();
        let capture = viewport
            .capture_frame(ViewportSurfaceKind::EditorWorld, CAPTURE_TIMEOUT)
            .map_err(RenderCoordinatorError::from);
        let width = viewport.width();
        let height = viewport.height();
        request_frames(&mut state.viewport_requests, VIEWPORT_SETTLE_FRAME_REQUESTS);
        capture.map(|bytes| (bytes, width, height))
    }

    pub fn capture_viewport(
        &self,
        width: Option<u32>,
        height: Option<u32>,
        preview_target: Option<RenderBufferMetrics>,
    ) -> Result<(Vec<u8>, u32, u32), RenderCoordinatorError> {
        let mut state = self.state_mut();
        let renderer = &mut state
            .views
            .as_mut()
            .ok_or(RenderCoordinatorError::Unavailable)?
            .viewport;
        let original_size = (renderer.width(), renderer.height());
        let original_scale = renderer.scale_factor();
        let resized_for_capture = width.is_some() && height.is_some();
        if let (Some(width), Some(height)) = (width, height) {
            renderer.resize(width.clamp(1, 4096), height.clamp(1, 4096));
        }
        if let Some(metrics) = preview_target {
            let (target_width, target_height) = metrics.size();
            renderer.set_screen_camera_preview_target(target_width, target_height, metrics.scale_factor);
        } else {
            renderer.clear_screen_camera_preview_target();
        }
        let capture = renderer
            .capture_frame(ViewportSurfaceKind::EditorWorld, CAPTURE_TIMEOUT)
            .map_err(RenderCoordinatorError::from);
        let captured_size = (renderer.width(), renderer.height());
        if resized_for_capture {
            renderer.resize_display(original_size.0, original_size.1, original_scale);
        }
        capture.map(|bytes| (bytes, captured_size.0, captured_size.1))
    }

    pub fn set_game_view_profile(&self, session: &mut acacia_editor::session::EditorSession, index: i32) -> bool {
        if session.set_game_view_profile(index).is_err() {
            return false;
        }
        self.request_game_view(VIEWPORT_SETTLE_FRAME_REQUESTS);
        self.request_viewport(VIEWPORT_SETTLE_FRAME_REQUESTS);
        true
    }

    pub fn game_view_size(&self) -> (u32, u32) {
        self.surface_size(|views| &*views.game_view)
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
        self.surface_size(|views| &*views.viewport)
    }

    /// Draw the authored `world` as the Game View shows it outside Play.
    pub fn capture_game_view(
        &self,
        width: Option<u32>,
        height: Option<u32>,
        world: &NodeFile,
    ) -> Result<(Vec<u8>, u32, u32), RenderCoordinatorError> {
        let mut state = self.state_mut();
        state.shown.game_view = None;
        let renderer = &mut state
            .views
            .as_mut()
            .ok_or(RenderCoordinatorError::Unavailable)?
            .game_view;
        let original_size = (renderer.width(), renderer.height());
        let original_scale = renderer.scale_factor();
        let resized_for_capture = width.is_some() && height.is_some();
        if let (Some(width), Some(height)) = (width, height) {
            renderer.resize(width.clamp(1, 4096), height.clamp(1, 4096));
        }
        let load_result = renderer
            .reload_runtime_world(world)
            .map_err(RenderCoordinatorError::GameViewReload);
        if let Err(error) = load_result {
            if resized_for_capture {
                renderer.resize_display(original_size.0, original_size.1, original_scale);
            }
            return Err(error);
        }
        let capture = renderer
            .capture_frame(ViewportSurfaceKind::RuntimeGameView, CAPTURE_TIMEOUT)
            .map_err(RenderCoordinatorError::from);
        let captured_size = (renderer.width(), renderer.height());
        if resized_for_capture {
            renderer.resize_display(original_size.0, original_size.1, original_scale);
        }
        capture.map(|bytes| (bytes, captured_size.0, captured_size.1))
    }
}
