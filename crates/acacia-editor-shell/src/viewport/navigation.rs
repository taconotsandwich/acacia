use glam::{Vec2, Vec3};

use super::ViewportRenderer;
use crate::viewport_contract::ViewportViewMode;

impl ViewportRenderer {
    pub fn set_view_mode(&mut self, mode: ViewportViewMode) {
        if self.view_mode == mode {
            self.view_mode_locked = true;
            return;
        }
        self.view_mode = mode;
        self.view_mode_locked = true;
        self.gizmo_drag = None;
        if mode == ViewportViewMode::D3 {
            self.disable_editor_camera_2d();
        }
        self.sync_navigation_overlay_state(self.current_surface);
    }

    pub fn view_mode(&self) -> ViewportViewMode {
        self.effective_view_mode()
    }

    pub(super) fn effective_view_mode(&self) -> ViewportViewMode {
        if !self.view_mode_locked && self.has_2d_editor_surface() && !self.has_3d_editor_surface() {
            ViewportViewMode::D2
        } else {
            self.view_mode
        }
    }

    pub fn orbit_view(&mut self, dx: f32, dy: f32) {
        if self.editor_2d_view_requested() && self.has_2d_editor_surface() {
            self.configure_editor_camera_2d();
            self.pan_editor_camera_2d(dx, dy);
        } else {
            self.editor_camera.orbit(dx, dy);
        }
    }

    pub fn pan_view(&mut self, dx: f32, dy: f32) {
        if self.editor_2d_view_requested() && self.has_2d_editor_surface() {
            self.configure_editor_camera_2d();
            self.pan_editor_camera_2d(dx, dy);
        } else {
            self.editor_camera.pan(dx, dy);
        }
    }

    pub fn look_view(&mut self, dx: f32, dy: f32) {
        if self.editor_2d_view_requested() && self.has_2d_editor_surface() {
            self.configure_editor_camera_2d();
            self.pan_editor_camera_2d(dx, dy);
        } else {
            self.editor_camera.look(dx, dy);
        }
    }

    pub fn zoom_view(&mut self, delta: f32) {
        if self.editor_2d_view_requested() && self.has_2d_editor_surface() {
            self.configure_editor_camera_2d();
            self.zoom_editor_camera_2d(delta);
        } else {
            self.editor_camera.zoom(delta);
        }
    }

    pub fn fly_view(&mut self, dir: Vec3, dt: f32) {
        if self.editor_2d_view_requested() && self.has_2d_editor_surface() {
            self.fly_editor_camera_2d(dir, dt);
        } else {
            self.editor_camera.fly(dir, dt);
        }
    }

    pub fn frame_origin(&mut self) {
        if self.editor_2d_view_requested() && self.has_2d_editor_surface() {
            self.editor_camera_2d_position = Vec2::ZERO;
            self.editor_camera_2d_world_height = Some(10.0);
        } else {
            self.editor_camera.frame(Vec3::ZERO, 5.0);
        }
    }
}
