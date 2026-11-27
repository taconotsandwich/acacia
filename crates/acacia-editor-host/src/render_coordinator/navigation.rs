use acacia_editor::session::ComponentFrameBounds;

use super::RenderCoordinator;
use crate::viewport_contract::{TransformValues, ViewportViewMode};

/// How the world viewport and the asset preview move, frame and pick.
impl RenderCoordinator {
    pub fn frame_viewport_selection(&self) -> bool {
        self.views_mut(|views| views.viewport.frame_selected())
    }

    pub fn selected_viewport_node_id(&self) -> Option<String> {
        self.views(|views| views.viewport.selected_node_id().map(str::to_string))
    }

    pub fn frame_viewport_node(&self, node_id: &str) -> bool {
        self.views_mut(|views| views.viewport.frame_node(node_id))
    }

    /// Frame node `node_id` by `bounds` in its own space.
    pub fn frame_viewport_node_bounds(&self, node_id: &str, bounds: ComponentFrameBounds) -> bool {
        self.views_mut(|views| {
            views.viewport.frame_node_bounds(
                node_id,
                glam::Vec3::from_array(bounds.center),
                glam::Vec3::from_array(bounds.extents),
            )
        })
    }

    pub fn frame_viewport_origin(&self) {
        self.views_mut(|views| views.viewport.frame_origin());
    }

    pub fn viewport_view_state(&self) -> (ViewportViewMode, bool) {
        match self.state().views.as_ref() {
            Some(views) => (
                views.viewport.view_mode(),
                views.viewport.navigation_overlay_visible(),
            ),
            None => (ViewportViewMode::D3, false),
        }
    }

    pub fn follows_game_camera_effects(&self) -> bool {
        self.views(|views| views.viewport.follows_game_camera_effects())
    }

    pub fn set_follow_game_camera_effects(&self, enabled: bool) {
        self.views_mut(|views| views.viewport.set_follow_game_camera_effects(enabled));
    }

    pub fn set_viewport_view_mode(&self, mode: ViewportViewMode) {
        self.views_mut(|views| views.viewport.set_view_mode(mode));
    }

    pub fn set_navigation_overlay_visible(&self, visible: bool) {
        self.views_mut(|views| views.viewport.set_navigation_overlay_visible(visible));
    }

    pub fn begin_gizmo_drag(&self, x: f64, y: f64, start: TransformValues) -> bool {
        self.views_mut(|views| views.viewport.try_begin_gizmo_drag(x, y, start))
    }

    pub fn pick_viewport_node(&self, x: f32, y: f32) -> Option<String> {
        self.views(|views| views.viewport.pick_node_at(x, y))
    }

    pub fn end_gizmo_drag(&self) {
        self.views_mut(|views| views.viewport.end_gizmo_drag());
    }

    pub fn update_gizmo_drag(&self, x: f64, y: f64) -> (Option<TransformValues>, Option<String>) {
        self.views(|views| {
            (
                views.viewport.gizmo_drag_to(x, y),
                views.viewport.selected_node_id().map(str::to_string),
            )
        })
    }

    pub fn orbit_viewport(&self, dx: f32, dy: f32) {
        self.views_mut(|views| views.viewport.orbit_view(dx, dy));
    }

    pub fn orbit_asset_preview(&self, dx: f32, dy: f32) {
        self.views_mut(|views| views.asset_preview.orbit_view(dx, dy));
        self.request_asset_preview(super::VIEWPORT_SINGLE_FRAME_REQUEST);
    }

    pub fn pan_viewport(&self, dx: f32, dy: f32) {
        self.views_mut(|views| views.viewport.pan_view(dx, dy));
    }

    pub fn look_viewport(&self, dx: f32, dy: f32) {
        self.views_mut(|views| views.viewport.look_view(dx, dy));
    }

    pub fn zoom_viewport(&self, delta: f32) {
        self.views_mut(|views| views.viewport.zoom_view(delta));
    }

    pub fn viewport_drop_position(&self, x: f32, y: f32) -> [f32; 3] {
        self.views(|views| views.viewport.drop_position_at(x, y))
    }

    /// The world ray (origin, direction) under render-buffer pixel `(x, y)`
    /// of the world viewport.
    pub fn viewport_ray(&self, x: f32, y: f32) -> ([f32; 3], [f32; 3]) {
        self.views(|views| views.viewport.ray_at(x, y))
    }

    /// The world ray through render-buffer pixel `(x, y)` of the asset preview.
    pub fn asset_preview_ray(&self, x: f32, y: f32) -> ([f32; 3], [f32; 3]) {
        self.views(|views| views.asset_preview.ray_at(x, y))
    }

    /// The render-buffer pixel of the asset preview a world point draws at.
    pub fn asset_preview_screen_point(&self, world: [f32; 3]) -> Option<[i32; 2]> {
        self.views(|views| views.asset_preview.screen_point(world))
    }
}
