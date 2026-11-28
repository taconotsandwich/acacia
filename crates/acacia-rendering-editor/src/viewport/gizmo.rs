macro_rules! world_view_visibility {
    ($test_visibility:vis) => {
use acacia_gizmos::{GizmoAxis, GizmoTool, gizmo_screen_scale};

use super::ViewportRenderer;
use super::gizmo_drag::{GizmoCamera, GizmoDrag};
use acacia_editor_host::viewport_contract::TransformValues;

impl ViewportRenderer {
    /// Set the active manipulation tool (translate / rotate / scale).
    #[doc(hidden)]
    pub fn set_gizmo_tool(&mut self, tool: GizmoTool) {
        self.gizmo_tool = tool;
    }

    /// Show or hide the transform gizmo. Hidden in the Select tool so clicks only
    /// pick; shown for Move/Rotate/Scale. Cancels any in-flight drag when hiding.
    #[doc(hidden)]
    pub fn set_gizmo_visible(&mut self, visible: bool) {
        self.gizmo_visible = visible;
        if !visible {
            self.gizmo_drag = None;
        }
    }

    /// The camera the view draws the gizmo with: the 2D editor camera while
    /// the 2D view is up (the overlay draws the 2D handles from its rect),
    /// else the 3D editor camera's eye, look-at target and vertical FOV.
    #[doc(hidden)]
    fn gizmo_camera(&self) -> GizmoCamera {
        if let Some(rect) = self.editor_2d_view_rect() {
            return GizmoCamera::Flat {
                rect,
                width: self.width,
                height: self.height,
            };
        }
        let eye = self.editor_camera.eye();
        let target = self.editor_camera.target();
        let fov = self
            .view_3d
            .as_ref()
            .and_then(|view| view.fov_y(&self.app.world))
            .map_or(std::f64::consts::FRAC_PI_4, f64::from);
        GizmoCamera::Perspective {
            eye: [eye.x as f64, eye.y as f64, eye.z as f64],
            target: [target.x as f64, target.y as f64, target.z as f64],
            fov,
            width: self.width,
            height: self.height,
        }
    }

    /// Hit-test the gizmo handles at viewport pixel `(x, y)`: the handles the
    /// view draws for the active tool, so grab zones line up with what is
    /// drawn. `GizmoAxis::None` when no handle is near or nothing is selected.
    #[doc(hidden)]
    pub fn gizmo_axis_at(&self, x: f64, y: f64) -> GizmoAxis {
        if !self.gizmo_visible {
            return GizmoAxis::None;
        }
        let Some(origin) = self.selected_world_position() else {
            return GizmoAxis::None;
        };
        self.gizmo_camera().hit_test(origin, self.gizmo_tool, x, y)
    }

    /// Hit-test the gizmo at `(x, y)` and, if an axis handle is grabbed, begin a
    /// drag from `start`. Returns true if a drag started — the caller then treats
    /// the gesture as a gizmo drag rather than a camera move or a click-select.
    #[doc(hidden)]
    pub fn try_begin_gizmo_drag(&mut self, x: f64, y: f64, start: TransformValues) -> bool {
        let axis = self.gizmo_axis_at(x, y);
        self.begin_gizmo_drag(axis, x, y, start)
    }

    /// Begin a gizmo drag on `axis`, capturing the start state from the selected
    /// node's local transform `start`. Returns false (no drag) if nothing is
    /// selected or the axis is None.
    #[doc(hidden)]
    pub fn begin_gizmo_drag(
        &mut self,
        axis: GizmoAxis,
        x: f64,
        y: f64,
        start: TransformValues,
    ) -> bool {
        if axis == GizmoAxis::None {
            return false;
        }
        let Some(origin) = self.selected_world_position() else {
            return false;
        };
        let Some(drag) = GizmoDrag::begin(
            self.gizmo_tool,
            axis,
            x,
            y,
            start,
            origin,
            &self.gizmo_camera(),
        ) else {
            return false;
        };
        self.gizmo_drag = Some(drag);
        true
    }

    /// Compute the node's new local transform for mouse position `(x, y)` during
    /// a gizmo drag, or `None` when not dragging. Reads only the camera + the
    /// captured drag start, so it is deterministic and unit-testable.
    #[doc(hidden)]
    pub fn gizmo_drag_to(&self, x: f64, y: f64) -> Option<TransformValues> {
        let drag = self.gizmo_drag.as_ref()?;
        drag.transform_at(x, y, &self.gizmo_camera())
    }

    /// End the current gizmo drag.
    #[doc(hidden)]
    pub fn end_gizmo_drag(&mut self) {
        self.gizmo_drag = None;
    }

    /// Position, size, and show/hide the gizmo axis boxes for the current
    /// selection. Called each frame before the engine tick (mirrors how the
    /// camera transform is pushed) so transform propagation never clobbers it.
    #[doc(hidden)]
    $test_visibility fn update_gizmo(&mut self) {
        let placement = if self.gizmo_visible {
            self.selected_world_position()
                .map(|origin| (origin, gizmo_screen_scale(origin, self.editor_camera.eye())))
        } else {
            None
        };

        if let Some(view) = self.view_3d.as_ref() {
            view.place_gizmo(&mut self.app.world, placement);
        }
    }
}
    };
}

#[cfg(feature = "test-support")]
world_view_visibility!(pub);
#[cfg(not(feature = "test-support"))]
world_view_visibility!(pub(crate));
