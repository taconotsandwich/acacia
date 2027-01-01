use acacia_core::engine::ToGlam;
use acacia_core::{Aabb3D, GizmoPivotMode, NodePose3D, Rect, TransformSpace};
use acacia_editor_protocol::viewport::SnapSettings;

use super::RenderCoordinator;
use crate::viewport_contract::ViewportViewMode;
use crate::world_view::extensions::{WorldViewPointer, WorldViewPointerOutcome, WorldViewPointerPhase};
use crate::world_view::light_handles::LightEdit;
use crate::world_view::{OrientationHit, ViewAxis};

/// How the world viewport and the asset preview move, frame and pick.
impl RenderCoordinator {
    pub fn frame_viewport_selection(&self) -> bool {
        self.views_mut(|views| views.viewport.frame_selected())
    }

    /// The viewport's active node: the last of its selection.
    pub fn selected_viewport_node_id(&self) -> Option<String> {
        self.views(|views| views.viewport.selection().last().cloned())
    }

    /// The nodes the viewport shows selected, the active node last.
    pub fn viewport_selection(&self) -> Vec<String> {
        self.views(|views| views.viewport.selection().to_vec())
    }

    pub fn frame_viewport_node(&self, node_id: &str) -> bool {
        self.views_mut(|views| views.viewport.frame_node(node_id))
    }

    /// Frame node `node_id` by `bounds` in its own space.
    pub fn frame_viewport_node_bounds(&self, node_id: &str, bounds: Aabb3D) -> bool {
        self.views_mut(|views| {
            views
                .viewport
                .frame_node_bounds(node_id, bounds.center().to_glam(), bounds.half_extents().to_glam())
        })
    }

    pub fn frame_viewport_origin(&self) {
        self.views_mut(|views| views.viewport.frame_origin());
    }

    pub fn viewport_view_state(&self) -> (ViewportViewMode, bool) {
        match self.state().views.as_ref() {
            Some(views) => (views.viewport.view_mode(), views.viewport.navigation_overlay_visible()),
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

    pub fn begin_gizmo_drag(&self, x: f64, y: f64, start: NodePose3D) -> bool {
        self.views_mut(|views| views.viewport.try_begin_gizmo_drag(x, y, start))
    }

    /// Offer a primary-button pointer event at buffer pixel `position` to the
    /// viewport's extensions.
    pub fn viewport_extension_pointer(
        &self,
        phase: WorldViewPointerPhase,
        position: [f32; 2],
    ) -> WorldViewPointerOutcome {
        self.views_mut(|views| views.viewport.extension_pointer(WorldViewPointer { phase, position }))
    }

    pub fn pick_viewport_node(&self, x: f32, y: f32) -> Option<String> {
        self.views(|views| views.viewport.pick_node_at(x, y))
    }

    /// The viewport's nodes the rectangle `rect`, in buffer pixels, meets.
    pub fn viewport_nodes_in_rect(&self, rect: Rect) -> Vec<String> {
        self.views(|views| views.viewport.nodes_in_rect(rect))
    }

    /// Show the viewport's box selection marquee over `rect`, in buffer
    /// pixels, or hide it, and draw the change.
    pub fn set_viewport_marquee(&self, rect: Option<Rect>) {
        self.views_mut(|views| views.viewport.set_marquee(rect));
        self.request_viewport(super::VIEWPORT_SINGLE_FRAME_REQUEST);
    }

    /// The part of the viewport's orientation widget at buffer pixel
    /// `(x, y)`.
    pub fn viewport_orientation_at(&self, x: f64, y: f64) -> Option<OrientationHit> {
        self.views(|views| views.viewport.orientation_at(x, y))
    }

    /// Turn the viewport to look down `axis`, and draw the turn.
    pub fn align_viewport(&self, axis: ViewAxis) {
        self.views_mut(|views| views.viewport.align_view(axis));
        self.request_viewport(super::VIEWPORT_SINGLE_FRAME_REQUEST);
    }

    /// Grab the viewport's light handle at buffer pixel `(x, y)`: the field
    /// it drags, at its value.
    pub fn begin_light_drag(&self, x: f64, y: f64) -> Option<LightEdit> {
        self.views_mut(|views| views.viewport.begin_light_drag(x, y))
    }

    /// Drag the grabbed light handle to buffer pixel `(x, y)`.
    pub fn light_drag_to(&self, x: f64, y: f64) -> Option<LightEdit> {
        self.views_mut(|views| views.viewport.light_drag_to(x, y))
    }

    /// Let go of the grabbed light handle, keeping its value or putting it
    /// back.
    pub fn end_light_drag(&self, keep: bool) -> Option<LightEdit> {
        self.views_mut(|views| views.viewport.end_light_drag(keep))
    }

    /// Grab the move gizmo an extension placed, when a part of it is under
    /// buffer pixel `(x, y)`.
    pub fn begin_anchor_drag(&self, x: f64, y: f64) -> bool {
        self.views_mut(|views| views.viewport.begin_anchor_drag(x, y))
    }

    /// Drag the grabbed anchor gizmo to buffer pixel `(x, y)`.
    pub fn anchor_drag_to(&self, x: f64, y: f64) -> WorldViewPointerOutcome {
        self.views_mut(|views| views.viewport.anchor_drag_to(x, y))
    }

    /// Let go of the grabbed anchor gizmo, or cancel its drag.
    pub fn end_anchor_drag(&self, keep: bool) -> WorldViewPointerOutcome {
        self.views_mut(|views| views.viewport.end_anchor_drag(keep))
    }

    pub fn end_gizmo_drag(&self) {
        self.views_mut(|views| views.viewport.end_gizmo_drag());
    }

    pub fn hover_gizmo(&self, x: f64, y: f64) -> bool {
        self.views_mut(|views| views.viewport.hover_gizmo(x, y))
    }

    pub fn set_viewport_transform_space(&self, space: TransformSpace) {
        self.views_mut(|views| views.viewport.set_transform_space(space));
    }

    pub fn set_viewport_gizmo_pivot(&self, pivot: GizmoPivotMode) {
        self.views_mut(|views| views.viewport.set_gizmo_pivot(pivot));
    }

    pub fn set_viewport_snap_settings(&self, snap: SnapSettings) {
        self.views_mut(|views| views.viewport.set_snap_settings(snap));
    }

    pub fn update_gizmo_drag(&self, x: f64, y: f64) -> (Option<NodePose3D>, Option<String>) {
        self.views(|views| {
            (
                views.viewport.gizmo_drag_to(x, y),
                views.viewport.selection().last().cloned(),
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

    /// World-space drop position at the center of the Viewport, or `[0, 0, 0]`
    /// when the editor links no World View.
    pub fn viewport_center_drop_position(&self) -> [f32; 3] {
        self.views(|views| {
            let width = views.viewport.width() as f32;
            let height = views.viewport.height() as f32;
            views.viewport.drop_position_at(width * 0.5, height * 0.5)
        })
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

#[cfg(test)]
#[path = "../tests/render_navigation.rs"]
mod tests;
