use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_render::frame_target::FrameTarget;

use super::camera::{EDITOR_CAMERA_CLEAR_COLOR, RenderSurface, perspective_pose};
use super::readback::{opaque_black, poll_readback, start_texture_readback};
use super::{ViewportGpuState, ViewportRenderer};
use acacia_editor_host::world_view::FrameOverrideError;
use acacia_editor_host::world_view::view_3d::{EditorFrame3d, ViewPose};

#[derive(Clone, Debug, PartialEq, Eq)]
enum SurfaceUpdate {
    Rendered,
    Failed(String),
    Unavailable,
    FrozenAfterDeviceLoss,
}

impl ViewportRenderer {
    pub(crate) fn pipelines_need_frame(&self) -> bool {
        self.pipeline_frame_pending || self.view_turning()
    }

    /// Render one frame of `surface` into `target`, a texture of this
    /// renderer's store, without reading it back. The renderer's own target
    /// is the world's frame target again afterwards.
    pub fn render_to_target(&mut self, surface: ViewportSurfaceKind, target: FrameTarget) -> Result<(), String> {
        let render_surface = match surface {
            ViewportSurfaceKind::EditorWorld => RenderSurface::Editor,
            ViewportSurfaceKind::RuntimeGameView => RenderSurface::Runtime,
        };
        let update = self.update_surface(render_surface, target);
        self.app.world.insert_resource(self.target.clone());
        match update {
            SurfaceUpdate::Rendered => Ok(()),
            SurfaceUpdate::Failed(error) => Err(error),
            SurfaceUpdate::Unavailable => Err("viewport frame could not render".into()),
            SurfaceUpdate::FrozenAfterDeviceLoss => Err("viewport GPU device was lost".into()),
        }
    }

    /// Render one frame from the current editor camera and return the last
    /// completed capture pixels as tightly packed RGBA8.
    pub fn render(&mut self) -> Vec<u8> {
        self.render_capture_with_surface(RenderSurface::Editor)
    }

    /// Render one Game View frame from the runtime/authored camera stack. Editor
    /// camera, grid, and gizmo overlays are disabled for this frame.
    pub fn render_runtime(&mut self) -> Vec<u8> {
        self.render_capture_with_surface(RenderSurface::Runtime)
    }

    /// Capture a new frame after its observed runtime asset dependencies resolve.
    /// Asset loading, rendering, and readback share one timeout. Neither failure nor
    /// timeout returns cached pixels.
    pub fn capture_frame(
        &mut self,
        surface: ViewportSurfaceKind,
        timeout: std::time::Duration,
    ) -> Result<Vec<u8>, String> {
        let deadline = std::time::Instant::now()
            .checked_add(timeout)
            .ok_or("viewport capture timeout is too large")?;
        let remaining = || {
            deadline
                .checked_duration_since(std::time::Instant::now())
                .filter(|remaining| !remaining.is_zero())
                .ok_or_else(|| "viewport capture exceeded its timeout".to_owned())
        };
        remaining()?;
        if self.poisoned {
            return Err("viewport rendering stopped after an engine failure".into());
        }
        if self.detect_device_loss() || !self.gpu_ready() {
            return Err("viewport capture requires an available GPU device".into());
        }
        if self.pending_readback.is_some() {
            self.wait_for_pending_readback(remaining()?)
                .ok_or("previous viewport readback failed or exceeded the capture timeout")?;
        }
        let surface = match surface {
            ViewportSurfaceKind::EditorWorld => RenderSurface::Editor,
            ViewportSurfaceKind::RuntimeGameView => RenderSurface::Runtime,
        };
        loop {
            remaining()?;
            let ready_before_render = self.capture_assets_ready()?;
            match self.update_surface(surface, self.target.clone()) {
                SurfaceUpdate::Rendered => {}
                SurfaceUpdate::Failed(error) => return Err(error),
                SurfaceUpdate::Unavailable => return Err("viewport frame could not render".into()),
                SurfaceUpdate::FrozenAfterDeviceLoss => {
                    return Err("viewport GPU device was lost during capture".into());
                }
            }
            let ready_after_render = self.capture_assets_ready()?;
            if ready_before_render
                && ready_after_render
                && !self.needs_more_convergence_frames()
                && !self.pipelines_need_frame()
            {
                break;
            }
            // A load can finish after frame preparation. Render again with the
            // resolved handles before submitting this capture's only readback.
            std::thread::yield_now();
        }
        remaining()?;
        // No older readback remains, so this submission belongs to the frame
        // rendered above. A failed submission leaves no pending capture.
        self.advance_surface_readback();
        self.wait_for_pending_readback(remaining()?)
            .ok_or_else(|| "current viewport readback failed or exceeded the capture timeout".into())
    }

    pub(super) fn capture_assets_ready(&self) -> Result<bool, String> {
        if self
            .app
            .world
            .get_resource::<acacia_loader::AssetServer>()
            .is_some_and(|server| server.has_pending_import_refreshes())
        {
            return Ok(false);
        }
        let assets = self.viewport_asset_status();
        if assets.failed != 0 || assets.missing != 0 {
            return Err(format!(
                "viewport capture has unresolved runtime asset dependencies: \
                 sprites={}, animation_clips={}, tilesets={}, tile_data={}, \
                 ui_documents={}, shape_profiles={}, loading={}, failed={}, missing={}",
                assets.sprites,
                assets.anim_clips,
                assets.tilesets,
                assets.tile_data,
                assets.ui_documents,
                assets.shape_profiles,
                assets.loading,
                assets.failed,
                assets.missing,
            ));
        }
        Ok(assets.loading == 0)
    }

    fn render_capture_with_surface(&mut self, surface: RenderSurface) -> Vec<u8> {
        if self.update_surface(surface, self.target.clone()) == SurfaceUpdate::Rendered
            && self.advance_surface_readback()
        {
            self.completed_readbacks += 1;
        }
        self.presentable_frame()
    }

    fn advance_surface_readback(&mut self) -> bool {
        let width = self.width;
        let height = self.height;
        let (completed, device_lost) = {
            let (app, pending_readback, last_frame) = (&self.app, &mut self.pending_readback, &mut self.last_frame);
            let gpu = app
                .world
                .get_resource::<GpuDevice>()
                .expect("ready GPU state implies GpuDevice present");
            let textures = app
                .world
                .get_resource::<TextureStore>()
                .expect("GpuPlugin inserts TextureStore");
            let texture = textures
                .texture(self.target.texture)
                .expect("frame target texture must be live");
            let _span = acacia_profiler::scope::ScopeGuard::new("gpu_capture_readback");
            let completed = poll_readback(pending_readback, last_frame, &gpu);
            if pending_readback.is_none() && !gpu.is_device_lost() {
                match start_texture_readback(&gpu, texture, width, height) {
                    Ok(pending) => *pending_readback = Some(pending),
                    Err(err) => {
                        tracing::warn!(
                            target: "viewport",
                            "failed to start viewport readback: {err}"
                        );
                    }
                }
            }
            (completed, gpu.is_device_lost())
        };
        self.apply_device_loss(device_lost);
        completed
    }

    fn update_surface(&mut self, surface: RenderSurface, target: FrameTarget) -> SurfaceUpdate {
        self.current_surface = surface;
        if self.poisoned {
            return SurfaceUpdate::Unavailable;
        }
        if self.gpu_state == ViewportGpuState::Lost || self.detect_device_loss() {
            return SurfaceUpdate::FrozenAfterDeviceLoss;
        }

        let direct = self.select_project_composition(surface);
        match surface {
            RenderSurface::Editor => {
                self.advance_view_turn(std::time::Instant::now());
                self.sync_camera_effects();
                self.prepare_editor_2d_view_for_render();
                // Render from the editor cameras alone: the authored runtime
                // cameras keep their enable state for the Game View.
                let view_2d_active = self.editor_2d_view_active();
                let frame = EditorFrame3d {
                    clear_color: self.editor_clear_color(),
                    view_2d_active,
                    tone_mapped_2d: view_2d_active
                        && self
                            .view_2d
                            .as_ref()
                            .is_some_and(|view| view.tone_mapped(&self.app.world)),
                    direct,
                };
                self.render_from_editor_camera_2d_alone(true);
                if let Some(view) = self.view_3d.as_ref() {
                    view.draw_editor(&mut self.app.world, frame);
                }
                self.update_screen_camera_authoring_preview();
                // Push the selection gizmo onto its axis-box entities before the
                // tick, so transform propagation leaves overlay transforms intact.
                if self.frame_override.is_none() {
                    self.update_gizmo();
                }
                self.publish_selection_outline(true);
                self.queue_tool_shapes();
            }
            RenderSurface::Runtime => {
                self.clear_screen_camera_authoring_preview();
                self.disable_editor_camera_2d();
                self.render_from_editor_camera_2d_alone(false);
                if let Some(view) = self.view_3d.as_ref() {
                    view.draw_runtime(&mut self.app.world);
                }
                self.publish_selection_outline(false);
            }
        }

        // Editor-only: publish the UI-document selection highlight into the
        // preview world before the tick, so the UI paint path (run inside the
        // tick) outlines the selected element. No-op unless a UI selection is
        // active, so the world viewport is unaffected.
        let info = self.extension_info(surface);
        for extension in &mut self.extensions {
            extension.before_update(&mut self.app.world, info);
        }

        // FrameTarget is consumed by render_pipeline_system as a world resource.
        self.app.world.insert_resource(target);
        {
            let _span = acacia_profiler::scope::ScopeGuard::new("engine_update");
            let pending_before = acacia_gpu::pipeline_cache::PipelineCache::pending_lookups_on_thread();
            let update = self.update_with_frame_override();
            self.report_decode_failures();
            self.pipeline_frame_pending =
                acacia_gpu::pipeline_cache::PipelineCache::pending_lookups_on_thread() != pending_before;
            if let Err(panic) = update {
                if self.detect_device_loss() {
                    return SurfaceUpdate::FrozenAfterDeviceLoss;
                }
                tracing::error!(
                    target: "viewport",
                    "engine tick panicked, freezing viewport: {}",
                    panic.message
                );
                self.poisoned = true;
                self.last_frame = opaque_black(self.width, self.height);
                return SurfaceUpdate::Unavailable;
            }
        }

        if self.detect_device_loss() {
            return SurfaceUpdate::FrozenAfterDeviceLoss;
        }
        if self.gpu_state == ViewportGpuState::Unavailable {
            return SurfaceUpdate::Unavailable;
        }
        let result = self
            .app
            .world
            .get_resource::<FrameTarget>()
            .ok_or_else(|| "viewport frame target is missing".to_string())
            .and_then(|target| target.render_result());
        if let Err(error) = result {
            return SurfaceUpdate::Failed(error);
        }
        self.track_asset_convergence();
        SurfaceUpdate::Rendered
    }

    fn update_with_frame_override(&mut self) -> Result<(), acacia_app::TickPanic> {
        let Some(frame) = self.frame_override.as_ref() else {
            return self.app.update_guarded();
        };
        match frame.draw(&mut self.app) {
            Ok(()) => Ok(()),
            Err(FrameOverrideError::Engine(error)) => Err(error),
            Err(FrameOverrideError::Override(error)) => {
                tracing::warn!(target: "viewport", "{error}");
                self.frame_override = None;
                Ok(())
            }
        }
    }

    fn select_project_composition(&mut self, surface: RenderSurface) -> bool {
        let enabled = matches!(surface, RenderSurface::Runtime) || self.editor_2d_view_requested();
        self.view_2d
            .as_ref()
            .is_some_and(|view| view.select_composition(&mut self.app.world, enabled))
    }

    fn detect_device_loss(&mut self) -> bool {
        let device_lost = self
            .app
            .world
            .get_resource::<GpuDevice>()
            .is_some_and(|gpu| gpu.is_device_lost());
        self.apply_device_loss(device_lost)
    }

    pub fn apply_device_loss(&mut self, device_lost: bool) -> bool {
        if device_lost {
            self.gpu_state = ViewportGpuState::Lost;
            self.pending_readback = None;
        }
        device_lost
    }

    fn prepare_editor_2d_view_for_render(&mut self) {
        if self.editor_2d_view_requested() {
            self.configure_editor_camera_2d();
        } else {
            self.disable_editor_camera_2d();
        }
    }

    /// The pose the scene view draws its 3D world from. While the 2D view
    /// is active it looks flat at the part of the z = 0 plane the 2D view
    /// shows, so the 3D world lies under the 2D layer there; otherwise it
    /// looks from the orbit camera, in perspective. Picking and the overlay
    /// take the same pose.
    pub(in crate::viewport) fn editor_view_pose(&self) -> ViewPose {
        let aspect = self.width as f32 / self.height.max(1) as f32;
        self.editor_2d_view_rect().map_or_else(
            || perspective_pose(self.editor_camera.global_transform(), aspect),
            ViewPose::Flat,
        )
    }

    /// Points the editor camera the way the scene view looks.
    pub(in crate::viewport) fn aim_editor_camera3d(&mut self) {
        let pose = self.editor_view_pose();
        if let Some(view) = self.view_3d.as_ref() {
            view.aim(&mut self.app.world, pose);
        }
    }

    /// Draw the 2D view through the editor's 2D camera alone, or through
    /// every camera.
    fn render_from_editor_camera_2d_alone(&mut self, alone: bool) {
        if let Some(view) = self.view_2d.as_ref() {
            view.render_alone(&mut self.app.world, alone);
        }
    }

    fn editor_clear_color(&self) -> [f32; 4] {
        self.view_2d
            .as_ref()
            .and_then(|view| view.runtime_background(&self.app.world))
            .unwrap_or(EDITOR_CAMERA_CLEAR_COLOR)
    }
}
