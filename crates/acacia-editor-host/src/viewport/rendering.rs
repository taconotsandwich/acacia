use acacia_ecs::GlobalTransform3D;
use acacia_editor::viewport::ViewportSurfaceKind;
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_render::CameraClearMode;
use acacia_render::frame_target::FrameTarget;
use acacia_render3d::components::MeshRenderer3D;
use acacia_render3d::{Camera3D, ExclusiveCamera3D, ExposureSettings, Projection, Skybox};

use super::camera::{EDITOR_CAMERA_CLEAR_COLOR, RenderSurface, perspective_projection};
use super::readback::{opaque_black, poll_readback, start_texture_readback};
use super::{ViewportGpuState, ViewportRenderer};
use crate::world_view::FrameOverrideError;

#[derive(Clone, Debug, PartialEq, Eq)]
enum SurfaceUpdate {
    Rendered,
    Failed(String),
    Unavailable,
    FrozenAfterDeviceLoss,
}

impl ViewportRenderer {
    pub(crate) fn pipelines_need_frame(&self) -> bool {
        self.pipeline_frame_pending
    }

    /// Render one frame of `surface` into `target`, a texture of this
    /// renderer's store, without reading it back. The renderer's own target
    /// is the world's frame target again afterwards.
    pub fn render_to_target(
        &mut self,
        surface: ViewportSurfaceKind,
        target: FrameTarget,
    ) -> Result<(), String> {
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
        self.wait_for_pending_readback(remaining()?).ok_or_else(|| {
            "current viewport readback failed or exceeded the capture timeout".into()
        })
    }

    fn capture_assets_ready(&self) -> Result<bool, String> {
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
            let (app, pending_readback, last_frame) =
                (&self.app, &mut self.pending_readback, &mut self.last_frame);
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
                self.sync_camera_effects();
                self.prepare_editor_2d_view_for_render();
                // Render from the editor cameras alone: the authored runtime
                // cameras keep their enable state for the Game View.
                let clear_mode = self.editor_clear_mode();
                let clear_color = self.editor_clear_color();
                let exposure = self.editor_camera_exposure();
                self.app
                    .world
                    .insert_resource(ExclusiveCamera3D(self.camera));
                self.render_from_editor_camera_2d_alone(true);
                self.app
                    .world
                    .set_component_enabled::<Camera3D>(self.camera, !direct);
                if let Some(camera) = self.app.world.get_component_mut::<Camera3D>(self.camera) {
                    camera.clear_mode = clear_mode;
                    camera.clear_color = clear_color;
                    camera.exposure = exposure;
                }
                self.set_editor_overlay_renderers(true);
                self.update_screen_camera_authoring_preview();
                // Push the selection gizmo onto its axis-box entities before the
                // tick, so transform propagation leaves overlay transforms intact.
                if self.frame_override.is_none() {
                    self.update_gizmo();
                }
                self.queue_tool_shapes();
            }
            RenderSurface::Runtime => {
                self.clear_screen_camera_authoring_preview();
                self.disable_editor_camera_2d();
                self.app.world.remove_resource::<ExclusiveCamera3D>();
                self.render_from_editor_camera_2d_alone(false);
                self.app
                    .world
                    .set_component_enabled::<Camera3D>(self.camera, false);
                self.set_editor_overlay_renderers(false);
            }
        }

        // Editor-only: publish the UI-document selection highlight into the
        // preview world before the tick, so the UI paint path (run inside the
        // tick) outlines the selected element. No-op unless a UI selection is
        // active, so the world viewport is unaffected.
        self.apply_ui_selection_highlight();
        self.sync_navigation_overlay_state(surface);

        // FrameTarget is consumed by render_pipeline_system as a world resource.
        self.app.world.insert_resource(target);
        {
            let _span = acacia_profiler::scope::ScopeGuard::new("engine_update");
            let pending_before =
                acacia_gpu::pipeline_cache::PipelineCache::pending_lookups_on_thread();
            let update = self.update_with_frame_override();
            self.pipeline_frame_pending =
                acacia_gpu::pipeline_cache::PipelineCache::pending_lookups_on_thread()
                    != pending_before;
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

    #[cfg(feature = "editor-package-acacia-rendering2d")]
    fn select_project_composition(&mut self, surface: RenderSurface) -> bool {
        let enabled = matches!(surface, RenderSurface::Runtime) || self.editor_2d_view_requested();
        crate::viewport_world::select_project_composition(&mut self.app, enabled)
    }

    #[cfg(not(feature = "editor-package-acacia-rendering2d"))]
    fn select_project_composition(&mut self, _surface: RenderSurface) -> bool {
        false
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

    #[cfg(feature = "editor-package-acacia-rendering2d")]
    fn prepare_editor_2d_view_for_render(&mut self) {
        if self.editor_2d_view_requested() {
            self.configure_editor_camera_2d();
        } else {
            self.disable_editor_camera_2d();
        }
    }

    #[cfg(not(feature = "editor-package-acacia-rendering2d"))]
    fn prepare_editor_2d_view_for_render(&mut self) {
        self.aim_editor_camera3d();
    }

    /// The pose and projection the scene view draws its 3D world from. While
    /// the 2D view is active it looks orthographically at the part of the
    /// z = 0 plane the 2D view shows, so the 3D world lies under the 2D layer
    /// there; otherwise it looks from the orbit camera, in perspective.
    /// Picking and the overlay take the same camera.
    pub(in crate::viewport) fn editor_view_camera3d(&self) -> (GlobalTransform3D, Projection) {
        let aspect = self.width as f32 / self.height.max(1) as f32;
        self.editor_2d_view_camera3d().unwrap_or_else(|| {
            (
                self.editor_camera.global_transform(),
                perspective_projection(aspect),
            )
        })
    }

    /// Points the editor's Camera3D the way the scene view looks.
    pub(in crate::viewport) fn aim_editor_camera3d(&mut self) {
        let (transform, projection) = self.editor_view_camera3d();
        if let Some(camera) = self.app.world.get_component_mut::<Camera3D>(self.camera) {
            camera.projection = projection;
        }
        if let Some(global) = self
            .app
            .world
            .get_component_mut::<GlobalTransform3D>(self.camera)
        {
            *global = transform;
        }
    }

    /// While `alone`, no authored `Camera2D` renders or is the active one, so
    /// the 3D view draws the sprites its camera sees in the world and the
    /// 2D view draws from the editor's own `Camera2D`.
    #[cfg(feature = "editor-package-acacia-rendering2d")]
    fn render_from_editor_camera_2d_alone(&mut self, alone: bool) {
        if alone {
            self.app
                .world
                .insert_resource(acacia_render2d::ExclusiveCamera2D(self.editor_camera_2d));
        } else {
            self.app
                .world
                .remove_resource::<acacia_render2d::ExclusiveCamera2D>();
        }
    }

    #[cfg(not(feature = "editor-package-acacia-rendering2d"))]
    fn render_from_editor_camera_2d_alone(&mut self, _alone: bool) {}

    #[cfg(feature = "editor-package-acacia-rendering2d")]
    fn editor_clear_color(&self) -> [f32; 4] {
        self.active_runtime_camera2d()
            .map_or(EDITOR_CAMERA_CLEAR_COLOR, |(_, camera, _)| {
                camera.background_color
            })
    }

    #[cfg(not(feature = "editor-package-acacia-rendering2d"))]
    fn editor_clear_color(&self) -> [f32; 4] {
        EDITOR_CAMERA_CLEAR_COLOR
    }

    /// The 3D view draws the sky the scene authors behind it, as the
    /// player's cameras do; the 2D view and a scene with no sky keep the
    /// editor clear. The skybox loader builds the sky during the tick, so
    /// this follows the sky the last tick built.
    fn editor_clear_mode(&self) -> CameraClearMode {
        let sky = self
            .app
            .world
            .get_resource::<Skybox>()
            .is_some_and(|skybox| skybox.enabled);
        if sky && !self.editor_2d_view_active() {
            CameraClearMode::Sky
        } else {
            CameraClearMode::SolidColor
        }
    }

    /// The 2D view of a project whose player tone-maps its 2D layer renders
    /// as that player's `Camera2D` does, without a photometric exposure, so
    /// the tone map returns the colours the layer draws.
    #[cfg(feature = "editor-package-acacia-rendering2d")]
    fn editor_camera_exposure(&self) -> ExposureSettings {
        if self.editor_2d_view_active()
            && crate::viewport_world::camera2d_layer_tone_mapped(&self.app)
        {
            // 2^compensation / (1.2 * 2^ev100) = 1.
            ExposureSettings {
                mode: Some(acacia_render::camera::ExposureMode::Fixed),
                ev100: 0.0,
                compensation: 1.2_f32.log2(),
                ..ExposureSettings::default()
            }
        } else {
            ExposureSettings::default()
        }
    }

    #[cfg(not(feature = "editor-package-acacia-rendering2d"))]
    fn editor_camera_exposure(&self) -> ExposureSettings {
        ExposureSettings::default()
    }

    fn set_editor_overlay_renderers(&mut self, visible: bool) {
        let grid_visible = visible && !self.editor_2d_view_active();
        self.app
            .world
            .set_component_enabled::<MeshRenderer3D>(self.grid_entity, grid_visible);
        for entity in self.gizmo_axes {
            self.app
                .world
                .set_component_enabled::<MeshRenderer3D>(entity, false);
        }
        for entity in self.gizmo_tips {
            self.app
                .world
                .set_component_enabled::<MeshRenderer3D>(entity, false);
        }
    }
}
