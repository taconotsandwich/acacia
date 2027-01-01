use acacia_core::engine::ToGlam;
macro_rules! world_view_visibility {
    ($test_visibility:vis) => {
use std::cell::Cell;

use acacia_core::{GizmoPivotMode, GizmoTool, NodePose3D, TransformSpace};
use acacia_editor_theme::Rgba8;
use acacia_editor_theme::viewport::{
    GIZMO_DELTA_SECTOR_ALPHA, GIZMO_DRAG_GHOST_ALPHA, GIZMO_DRAG_GUIDE_ALPHA, GIZMO_HOVER_WHITE_MIX,
    GIZMO_LOCKED_ALPHA,
    GIZMO_PLANE_FILL_ALPHA, GIZMO_RECT_BORDER_ALPHA, GIZMO_SCREEN_RING_ALPHA, GIZMO_UNIFORM_CUBE_ALPHA,
    ViewportPalette, rgba_f32,
};
use acacia_gizmos::handles::TransformDrag;
use acacia_gizmos::{
    GizmoAxis, GizmoSnapSpec, Gizmos2D, Gizmos3D, TransformGizmoPalette, TransformGizmoPart, TransformGizmoState,
    draw_transform_gizmo_2d, draw_transform_gizmo_3d,
};
use glam::Vec2;

use super::ViewportRenderer;
use super::gizmo_drag::{GizmoCamera, axis_to_part, part_to_axis};

impl ViewportRenderer {
    /// Set the active manipulation tool (translate / rotate / scale / universal / rect).
    #[doc(hidden)]
    pub fn set_gizmo_tool(&mut self, tool: GizmoTool) {
        self.gizmo_tool = tool;
    }

    /// Set whether transform gizmo axes follow world (`Global`) or node (`Local`) orientation.
    #[doc(hidden)]
    pub fn set_transform_space(&mut self, space: TransformSpace) {
        self.gizmo_space = space;
    }

    /// Set whether gizmo handles anchor at node pivot (`Pivot`) or bounds center (`Center`).
    #[doc(hidden)]
    pub fn set_gizmo_pivot(&mut self, pivot: GizmoPivotMode) {
        self.gizmo_pivot = pivot;
    }

    /// Configure transform snap settings active during gizmo drags.
    #[doc(hidden)]
    pub fn set_snap_settings(&mut self, snap: GizmoSnapSpec) {
        self.gizmo_snap = snap;
    }

    /// Enable or disable `1 / PPU` pixel snapping for 2D World View drags.
    #[doc(hidden)]
    pub fn set_pixel_snap_2d(&mut self, enabled: bool) {
        self.pixel_snap_2d = enabled;
    }

    /// Whether `1 / PPU` pixel snapping is active for 2D World View drags.
    #[doc(hidden)]
    pub fn pixel_snap_2d(&self) -> bool {
        self.pixel_snap_2d
    }

    /// World step of one art pixel (`1 / PPU`) in the active 2D view when `enabled`, else `None`.
    pub(super) fn pixel_snap_2d_step_if(&self, enabled: bool) -> Option<f32> {
        if !enabled || self.editor_2d_view_rect().is_none() {
            return None;
        }
        let ppu = self
            .view_2d
            .as_ref()
            .and_then(|view| view.pixels_per_unit(&self.app.world))
            .unwrap_or(100.0)
            .max(f32::EPSILON);
        Some(1.0 / ppu)
    }

    /// Effective gizmo snap spec and whether 2D absolute `1 / PPU` grid
    /// snapping is active.
    pub(super) fn effective_gizmo_snap(&self) -> (GizmoSnapSpec, bool) {
        if let Some(pixel_step) = self.pixel_snap_2d_step_if(self.pixel_snap_2d) {
            (
                GizmoSnapSpec {
                    enabled: true,
                    move_step: pixel_step,
                    ..self.gizmo_snap
                },
                true,
            )
        } else {
            (self.gizmo_snap, false)
        }
    }

    /// Show or hide the transform gizmo. Hidden in the Select tool so clicks only
    /// pick; shown for transform tools. Cancels any in-flight drag when hiding.
    #[doc(hidden)]
    pub fn set_gizmo_visible(&mut self, visible: bool) {
        self.gizmo_visible = visible;
        if !visible {
            self.gizmo_drag = None;
            self.gizmo_hovered = TransformGizmoPart::None;
            self.gizmo_active = TransformGizmoPart::None;
        }
    }

    /// The camera the view draws the gizmo with: the 2D editor camera while
    /// the 2D view is up, else the 3D editor camera's eye, look-at target and vertical FOV.
    #[doc(hidden)]
    pub(super) fn gizmo_camera(&self) -> GizmoCamera {
        if let Some(rect) = self.editor_2d_view_rect() {
            return GizmoCamera::Flat {
                rect,
                width: self.width,
                height: self.height,
                scale_factor: self.scale_factor as f32,
            };
        }
        let eye = self.editor_camera.eye();
        let target = self.editor_camera.target();
        let fov = self
            .view_3d
            .as_ref()
            .and_then(|view| view.fov_y(&self.app.world))
            .map_or(f64::from(super::camera::EDITOR_CAMERA_FOV_Y), f64::from);
        GizmoCamera::Perspective {
            eye: [eye.x as f64, eye.y as f64, eye.z as f64],
            target: [target.x as f64, target.y as f64, target.z as f64],
            fov,
            width: self.width,
            height: self.height,
            scale_factor: self.scale_factor as f32,
        }
    }

    /// The single camera projection shared by viewport picking, tools, gizmos
    /// and world-to-screen queries (2D ortho, 3D view, or editor camera).
    #[doc(hidden)]
    pub(super) fn gizmo_camera_view(&self) -> acacia_gizmos::GizmoCameraView {
        let view_proj_3d = self
            .view_3d
            .as_ref()
            .map(|view| view.view_projection(self.editor_view_pose()));
        self.gizmo_camera().to_camera_view(view_proj_3d)
    }

    /// Hit-test the interactive gizmo part at viewport pixel `(x, y)`, of
    /// the gizmo an extension placed or else the selected node's. The
    /// orientation widget takes the pointer first: no part is hit over it.
    #[doc(hidden)]
    pub fn gizmo_part_at(&self, x: f64, y: f64) -> TransformGizmoPart {
        if self.orientation_at(x, y).is_some() {
            return TransformGizmoPart::None;
        }
        self.gizmo_target()
            .map_or(TransformGizmoPart::None, |target| self.target_part_at(&target, x, y))
    }

    /// Hit-test the gizmo axis at viewport pixel `(x, y)`.
    #[doc(hidden)]
    pub fn gizmo_axis_at(&self, x: f64, y: f64) -> GizmoAxis {
        part_to_axis(self.gizmo_part_at(x, y))
    }

    /// Update the hovered gizmo part for `(x, y)` and rest the pointer
    /// there, where the next frame outlines the node under it. Returns
    /// whether the hovered part or the pointer changed, so a frame is due.
    #[doc(hidden)]
    pub fn hover_gizmo(&mut self, x: f64, y: f64) -> bool {
        let next = if self.gizmo_drag.is_some() {
            self.gizmo_active
        } else {
            self.gizmo_part_at(x, y)
        };
        let changed = self.gizmo_hovered != next;
        self.gizmo_hovered = next;
        let point = Some((x as f32, y as f32));
        let moved = self.hover_point != point;
        self.hover_point = point;
        changed || moved
    }

    /// Hit-test the gizmo at `(x, y)` and, if any handle part is grabbed, begin a
    /// drag from `start`. Returns true if a drag started.
    #[doc(hidden)]
    pub fn try_begin_gizmo_drag(&mut self, x: f64, y: f64, start: NodePose3D) -> bool {
        let part = self.gizmo_part_at(x, y);
        self.begin_gizmo_part_drag(part, x, y, start)
    }

    /// Begin a gizmo drag on `axis`, capturing the start state from the selected
    /// node's local transform `start`.
    #[doc(hidden)]
    pub fn begin_gizmo_drag(&mut self, axis: GizmoAxis, x: f64, y: f64, start: NodePose3D) -> bool {
        self.begin_gizmo_part_drag(axis_to_part(axis), x, y, start)
    }

    /// Begin a drag of the selected node's gizmo; none while an extension
    /// holds the gizmo at its anchor.
    fn begin_gizmo_part_drag(&mut self, part: TransformGizmoPart, x: f64, y: f64, start: NodePose3D) -> bool {
        if part == TransformGizmoPart::None || self.gizmo_anchor().is_some() {
            return false;
        }
        let Some(world_pose) = self.selected_world_pose() else {
            return false;
        };
        let origin = world_pose.position;
        let parent_world = self.selected_parent_world_pose();
        let world_rotation = if parent_world == NodePose3D::IDENTITY {
            start.rotation
        } else {
            world_pose.rotation
        };
        let rect_bounds = self.selected_rect_bounds();
        let (snap, pixel_grid_snap_2d) = self.effective_gizmo_snap();
        let camera = self.gizmo_camera();
        let view_proj_3d = self
            .view_3d
            .as_ref()
            .map(|view| view.view_projection(self.editor_view_pose()));
        let cam_view = camera.to_camera_view(view_proj_3d);
        let Some(drag) = TransformDrag::begin_in_world(
            self.gizmo_tool,
            part,
            self.gizmo_space,
            snap,
            pixel_grid_snap_2d,
            Vec2::new(x as f32, y as f32),
            start,
            origin.to_glam(),
            world_rotation.to_glam(),
            parent_world,
            rect_bounds.map(|(size, _)| size),
            rect_bounds.map_or(Vec2::ZERO, |(_, offset)| offset),
            &cam_view,
        )
        .map(|drag| drag.with_gizmo_scale(camera.screen_scale(origin.to_glam()))) else {
            return false;
        };
        self.gizmo_active = part;
        self.gizmo_hovered = part;
        self.gizmo_drag = Some((drag, Cell::new(0.0)));
        true
    }

    /// Compute the node's new local transform for mouse position `(x, y)` during
    /// a gizmo drag, or `None` when not dragging.
    #[doc(hidden)]
    pub fn gizmo_drag_to(&self, x: f64, y: f64) -> Option<NodePose3D> {
        let (drag, delta_angle) = self.gizmo_drag.as_ref()?;
        let (pose, angle) = drag.evaluate(Vec2::new(x as f32, y as f32), &self.gizmo_camera_view())?;
        delta_angle.set(angle);
        Some(pose)
    }

    /// End the current gizmo drag.
    #[doc(hidden)]
    pub fn end_gizmo_drag(&mut self) {
        self.gizmo_drag = None;
        self.gizmo_active = TransformGizmoPart::None;
    }

    /// Queue the GPU-backed transform manipulator, at an extension's anchor
    /// or on the current selection, into [`Gizmos2D`] / [`Gizmos3D`] before
    /// the engine tick.
    #[doc(hidden)]
    $test_visibility fn update_gizmo(&mut self) {
        let Some(target) = self.gizmo_target() else {
            return;
        };
        let pose = target.pose;
        let cam_view = self.gizmo_camera_view();
        let (start_pose, drag_delta_angle, drag_active) = match &self.gizmo_drag {
            Some((drag, delta_angle)) => (drag.start_pose(), delta_angle.get(), true),
            None => (pose, 0.0, false),
        };
        let (snap, _) = self.effective_gizmo_snap();
        let state = TransformGizmoState {
            tool: target.tool,
            space: target.space,
            pivot_mode: self.gizmo_pivot,
            snap,
            hovered: self.gizmo_hovered,
            active: self.gizmo_active,
            pose,
            start_pose,
            drag_delta_angle,
            drag_active,
            locked_axes: target.locked,
            rect_size: target.rect_bounds.map(|(size, _)| size),
            rect_offset: target.rect_bounds.map_or(Vec2::ZERO, |(_, offset)| offset),
        };
        let gizmo_palette = transform_gizmo_palette(&self.palette());
        if self.editor_2d_view_rect().is_some() {
            if let Some(mut gizmos) = self.app.world.get_resource_mut::<Gizmos2D>() {
                let size_2d = target.rect_bounds.map_or(Vec2::ZERO, |(size, _)| size);
                draw_transform_gizmo_2d(&mut gizmos, &state, size_2d, &cam_view, &gizmo_palette);
            }
        } else if let Some(mut gizmos) = self.app.world.get_resource_mut::<Gizmos3D>() {
            draw_transform_gizmo_3d(&mut gizmos, &state, &cam_view, &gizmo_palette);
        }
    }
}

/// The transform gizmo's colors from the viewport palette: each part in its
/// token at the opacity the viewport gives that part.
#[doc(hidden)]
$test_visibility fn transform_gizmo_palette(palette: &ViewportPalette) -> TransformGizmoPalette {
    let rgba = |color: Rgba8, alpha: f32| {
        let [r, g, b, _] = rgba_f32(color);
        acacia_core::engine::color(r, g, b, alpha)
    };
    TransformGizmoPalette {
        axis_x: rgba(palette.axis_x, 1.0),
        axis_y: rgba(palette.axis_y, 1.0),
        axis_z: rgba(palette.axis_z, 1.0),
        plane_xy: rgba(palette.axis_z, GIZMO_PLANE_FILL_ALPHA),
        plane_xz: rgba(palette.axis_y, GIZMO_PLANE_FILL_ALPHA),
        plane_yz: rgba(palette.axis_x, GIZMO_PLANE_FILL_ALPHA),
        screen_ring: rgba(palette.text_2, GIZMO_SCREEN_RING_ALPHA),
        uniform_cube: rgba(palette.text, GIZMO_UNIFORM_CUBE_ALPHA),
        rect_border: rgba(palette.accent, GIZMO_RECT_BORDER_ALPHA),
        hover_white_mix: GIZMO_HOVER_WHITE_MIX,
        active: rgba(palette.text, 1.0),
        locked: rgba(palette.text_3, GIZMO_LOCKED_ALPHA),
        ghost: rgba(palette.text, GIZMO_DRAG_GHOST_ALPHA),
        guide: rgba(palette.text, GIZMO_DRAG_GUIDE_ALPHA),
        delta_fill: rgba(palette.accent, GIZMO_DELTA_SECTOR_ALPHA),
    }
}
    };
}

#[cfg(feature = "test-support")]
world_view_visibility!(pub);
#[cfg(not(feature = "test-support"))]
world_view_visibility!(pub(crate));
