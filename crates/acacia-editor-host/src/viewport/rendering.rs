use acacia_ecs::GlobalTransform3D;
use acacia_editor::viewport::{
    ViewportOverlayPlane, ViewportPresentationSurface, ViewportReadiness, ViewportSurfaceKind,
    ViewportTextureId,
};
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_render::CameraClearMode;
use acacia_render3d::components::MeshRenderer3D;
use acacia_render3d::{Camera3D, Projection};

use super::camera::{RenderSurface, EDITOR_CAMERA_CLEAR_COLOR};
use super::readback::{opaque_black, poll_readback, start_texture_readback};
use super::{ViewportGpuState, ViewportRenderer};
use crate::viewport_contract::AuthoringOverlay;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SurfaceUpdate {
    Rendered,
    Unavailable,
    FrozenAfterDeviceLoss,
}

pub type PreparedViewportFrame<'frame> = (
    ViewportPresentationSurface,
    &'frame [u8],
    Option<AuthoringOverlay>,
);

pub struct ViewportGpuFrame {
    pub target: acacia_render::frame_target::FrameTarget,
    pub view: acacia_gpu::api::TextureView,
    pub surface: ViewportSurfaceKind,
    pub scale_factor: f64,
}

impl ViewportRenderer {
    /// Render into the engine target without submitting or polling a CPU capture.
    /// The view retains the texture across resizes and uses this renderer's device.
    /// CPU authoring overlays are available through the separate capture path.
    pub fn render_to_target(
        &mut self,
        surface: ViewportSurfaceKind,
    ) -> Result<ViewportGpuFrame, String> {
        let render_surface = match surface {
            ViewportSurfaceKind::EditorWorld => RenderSurface::Editor,
            ViewportSurfaceKind::RuntimeGameView => RenderSurface::Runtime,
        };
        match self.update_surface(render_surface) {
            SurfaceUpdate::Rendered => {}
            SurfaceUpdate::Unavailable => return Err("viewport frame could not render".into()),
            SurfaceUpdate::FrozenAfterDeviceLoss => {
                return Err("viewport GPU device was lost".into())
            }
        }
        let textures = self
            .app
            .world
            .get_resource::<TextureStore>()
            .ok_or("viewport texture store is unavailable")?;
        let view = textures
            .view(self.target.texture)
            .map_err(|error| error.to_string())?
            .clone();
        Ok(ViewportGpuFrame {
            target: self.target.clone(),
            view,
            surface,
            scale_factor: self.scale_factor,
        })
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
            match self.update_surface(surface) {
                SurfaceUpdate::Rendered => {}
                SurfaceUpdate::Unavailable => return Err("viewport frame could not render".into()),
                SurfaceUpdate::FrozenAfterDeviceLoss => {
                    return Err("viewport GPU device was lost during capture".into());
                }
            }
            let ready_after_render = self.capture_assets_ready()?;
            if ready_before_render && ready_after_render {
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
                 ui_documents={}, loading={}, failed={}, missing={}",
                assets.sprites,
                assets.anim_clips,
                assets.tilesets,
                assets.tile_data,
                assets.ui_documents,
                assets.loading,
                assets.failed,
                assets.missing,
            ));
        }
        Ok(assets.loading == 0)
    }

    pub fn presentation_frame(
        &mut self,
        surface: Option<ViewportSurfaceKind>,
    ) -> Option<PreparedViewportFrame<'_>> {
        if let Some(surface) = surface {
            let surface = match surface {
                ViewportSurfaceKind::EditorWorld => RenderSurface::Editor,
                ViewportSurfaceKind::RuntimeGameView => RenderSurface::Runtime,
            };
            match self.update_surface(surface) {
                SurfaceUpdate::Rendered => {
                    if self.advance_surface_readback() {
                        self.completed_readbacks += 1;
                    }
                }
                SurfaceUpdate::FrozenAfterDeviceLoss => {}
                SurfaceUpdate::Unavailable => return None,
            }
        } else if !self.poll_pending_readback() {
            return None;
        }

        let surface = self.presentation_surface();
        let overlay = match self.current_surface {
            RenderSurface::Editor => self.authoring_overlay(),
            RenderSurface::Runtime => None,
        };
        Some((surface, &self.last_frame, overlay))
    }

    fn presentation_surface(&self) -> ViewportPresentationSurface {
        let (kind, overlay_plane) = match self.current_surface {
            RenderSurface::Editor => (
                ViewportSurfaceKind::EditorWorld,
                ViewportOverlayPlane::Separate,
            ),
            RenderSurface::Runtime => (
                ViewportSurfaceKind::RuntimeGameView,
                ViewportOverlayPlane::None,
            ),
        };
        ViewportPresentationSurface::cpu_readback(
            kind,
            ViewportTextureId::new(self.target.texture.to_bits()),
            self.width,
            self.height,
            self.scale_factor,
            ViewportReadiness {
                readback_pending: self.pending_readback.is_some(),
                completed_readbacks: self.completed_readbacks,
            },
            overlay_plane,
        )
    }

    fn render_capture_with_surface(&mut self, surface: RenderSurface) -> Vec<u8> {
        if self.update_surface(surface) == SurfaceUpdate::Rendered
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

    fn update_surface(&mut self, surface: RenderSurface) -> SurfaceUpdate {
        self.current_surface = surface;
        if self.poisoned {
            return SurfaceUpdate::Unavailable;
        }
        if self.gpu_state == ViewportGpuState::Lost || self.detect_device_loss() {
            return SurfaceUpdate::FrozenAfterDeviceLoss;
        }

        match surface {
            RenderSurface::Editor => {
                let editor_2d_active = self.prepare_editor_2d_view_for_render();
                // Push the editor camera's current pose and aspect onto the
                // camera entity. Its high priority makes the Viewport independent
                // from authored runtime cameras.
                let transform = self.editor_camera.global_transform();
                let aspect = self.width as f32 / self.height.max(1) as f32;
                let clear_color = self.editor_clear_color();
                self.app
                    .world
                    .set_component_enabled::<Camera3D>(self.camera, !editor_2d_active);
                if let Some(camera) = self.app.world.get_component_mut::<Camera3D>(self.camera) {
                    if !editor_2d_active {
                        if let Projection::Perspective { aspect: a, .. } = &mut camera.projection {
                            *a = aspect;
                        }
                        camera.clear_mode = CameraClearMode::SolidColor;
                        camera.clear_color = clear_color;
                    }
                }
                if let Some(global) = self
                    .app
                    .world
                    .get_component_mut::<GlobalTransform3D>(self.camera)
                {
                    *global = transform;
                }
                self.set_editor_overlay_renderers(true);
                self.update_screen_camera_authoring_preview();
                // Push the selection gizmo onto its axis-box entities before the
                // tick, so transform propagation leaves overlay transforms intact.
                self.update_gizmo();
            }
            RenderSurface::Runtime => {
                self.clear_screen_camera_authoring_preview();
                self.disable_editor_camera_2d();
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
        #[cfg(feature = "editor-package-acacia-ui")]
        self.apply_ui_selection_highlight();
        self.sync_navigation_overlay_state(surface);

        // FrameTarget is consumed by render_pipeline_system as a world resource.
        self.app.world.insert_resource(self.target.clone());
        {
            let _span = acacia_profiler::scope::ScopeGuard::new("engine_update");
            if let Err(panic) = self.app.update_guarded() {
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
        SurfaceUpdate::Rendered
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
    fn prepare_editor_2d_view_for_render(&mut self) -> bool {
        if self.editor_2d_view_requested() {
            self.configure_editor_camera_2d();
        } else {
            self.disable_editor_camera_2d();
        }
        self.editor_2d_view_active()
    }

    #[cfg(not(feature = "editor-package-acacia-rendering2d"))]
    fn prepare_editor_2d_view_for_render(&mut self) -> bool {
        false
    }

    #[cfg(feature = "editor-package-acacia-rendering2d")]
    fn editor_clear_color(&self) -> [f32; 4] {
        acacia_render2d::active_camera2d_background(&self.app.world)
            .unwrap_or(EDITOR_CAMERA_CLEAR_COLOR)
    }

    #[cfg(not(feature = "editor-package-acacia-rendering2d"))]
    fn editor_clear_color(&self) -> [f32; 4] {
        EDITOR_CAMERA_CLEAR_COLOR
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
