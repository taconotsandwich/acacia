use acacia_ecs::GlobalTransform3D;
use acacia_gpu::{GpuDevice, TextureStore};
use acacia_render::camera::{Camera3D, CameraClearMode, Projection};
use acacia_render::components::MeshRenderer;

use super::camera::{RenderSurface, EDITOR_CAMERA_CLEAR_COLOR};
use super::readback::{opaque_black, poll_readback, start_texture_readback};
use super::ViewportRenderer;

impl ViewportRenderer {
    /// Render one frame from the current editor camera and return the last
    /// completed pixels as tightly packed RGBA8.
    pub fn render(&mut self) -> Vec<u8> {
        self.render_with_surface(RenderSurface::Editor)
    }

    /// Render one Game View frame from the runtime/authored camera stack. Editor
    /// camera, grid, and gizmo overlays are disabled for this frame.
    pub fn render_runtime(&mut self) -> Vec<u8> {
        self.render_with_surface(RenderSurface::Runtime)
    }

    fn render_with_surface(&mut self, surface: RenderSurface) -> Vec<u8> {
        self.current_surface = surface;
        // Once a tick has panicked the world is left mid-unwind; do not keep
        // driving it (per `App::update_guarded`'s contract). Freeze on a blank
        // frame rather than re-ticking a corrupted `App` every frame.
        if self.poisoned {
            return self.last_frame.clone();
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
                if let Some(camera) = self.app.world.get_component_mut::<Camera3D>(self.camera) {
                    camera.enabled = !editor_2d_active;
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
                if let Some(camera) = self.app.world.get_component_mut::<Camera3D>(self.camera) {
                    camera.enabled = false;
                }
                self.set_editor_overlay_renderers(false);
            }
        }

        // Editor-only: publish the UI-document selection highlight into the
        // preview world before the tick, so the UI paint path (run inside the
        // tick) outlines the selected element. No-op unless a UI selection is
        // active, so the world viewport is unaffected.
        #[cfg(feature = "editor-package-acacia-ui")]
        self.apply_ui_selection_highlight();

        // FrameTarget is consumed by render_pipeline_system as a world resource.
        self.app.world.insert_resource(self.target.clone());
        // Instrument the editor's own frame so the profiler panel's Spans column
        // shows real sub-frame regions (engine tick vs CPU readback). These are
        // main-thread spans drained by `profiler_finalize` on the next tick.
        {
            let _span = acacia_profiler::scope::ScopeGuard::new("engine_update");
            if let Err(panic) = self.app.update_guarded() {
                tracing::error!(
                    target: "viewport",
                    "engine tick panicked, freezing viewport: {}",
                    panic.message
                );
                // Stop driving the corrupted world on subsequent frames.
                self.poisoned = true;
                return opaque_black(self.width, self.height);
            }
        }

        if !self.gpu_ready {
            self.last_frame = opaque_black(self.width, self.height);
            return self.last_frame.clone();
        }

        let width = self.width;
        let height = self.height;
        let completed = {
            let (app, pending_readback, last_frame) =
                (&self.app, &mut self.pending_readback, &mut self.last_frame);
            let gpu = app
                .world
                .get_resource::<GpuDevice>()
                .expect("gpu_ready implies GpuDevice present");
            let textures = app
                .world
                .get_resource::<TextureStore>()
                .expect("GpuPlugin inserts TextureStore");
            let texture = textures
                .texture(self.target.texture)
                .expect("frame target texture must be live");
            let _span = acacia_profiler::scope::ScopeGuard::new("gpu_readback");
            let completed = poll_readback(pending_readback, last_frame, gpu);
            if pending_readback.is_none() {
                *pending_readback = Some(start_texture_readback(gpu, texture, width, height));
            }
            completed
        };
        if completed {
            self.completed_readbacks += 1;
        }
        self.presentable_frame()
    }

    #[cfg(feature = "editor-package-acacia-render2d")]
    fn prepare_editor_2d_view_for_render(&mut self) -> bool {
        if self.editor_2d_view_requested() {
            self.configure_editor_camera_2d();
        } else {
            self.disable_editor_camera_2d();
        }
        self.editor_2d_view_active()
    }

    #[cfg(not(feature = "editor-package-acacia-render2d"))]
    fn prepare_editor_2d_view_for_render(&mut self) -> bool {
        false
    }

    #[cfg(feature = "editor-package-acacia-render2d")]
    fn editor_clear_color(&self) -> [f32; 4] {
        acacia_render2d::active_camera2d_background(&self.app.world)
            .unwrap_or(EDITOR_CAMERA_CLEAR_COLOR)
    }

    #[cfg(not(feature = "editor-package-acacia-render2d"))]
    fn editor_clear_color(&self) -> [f32; 4] {
        EDITOR_CAMERA_CLEAR_COLOR
    }

    fn set_editor_overlay_renderers(&mut self, visible: bool) {
        let grid_visible = visible && !self.editor_2d_view_active();
        if let Some(renderer) = self
            .app
            .world
            .get_component_mut::<MeshRenderer>(self.grid_entity)
        {
            renderer.enabled = grid_visible;
        }
        for entity in self.gizmo_axes {
            if let Some(renderer) = self.app.world.get_component_mut::<MeshRenderer>(entity) {
                renderer.enabled = false;
            }
        }
        for entity in self.gizmo_tips {
            if let Some(renderer) = self.app.world.get_component_mut::<MeshRenderer>(entity) {
                renderer.enabled = false;
            }
        }
    }
}
