//! The move gizmo an extension places on a world point of its own, in place
//! of the selected node's gizmo: the view draws it there, hovers it, and
//! drags its point, reporting each move to that extension and never to a
//! node.

use acacia_core::engine::{ToGlam, ToScript};
use std::cell::Cell;

use acacia_core::{GizmoTool, NodePose3D, Quaternion, TransformSpace, Vector3};
use acacia_editor_host::world_view::extensions::{
    WorldViewExtension, WorldViewGizmoAnchor, WorldViewGizmoPhase, WorldViewPointerOutcome,
};
use acacia_gizmos::TransformGizmoPart;
use acacia_gizmos::handles::TransformDrag;
use glam::{BVec3, Vec2, Vec3};

use super::ViewportRenderer;

/// A drag of the gizmo at an extension's anchor.
pub(super) struct AnchorDrag {
    /// The index of the extension whose anchor it is.
    extension: usize,
    locked: [bool; 3],
    /// Where the anchor stood when the drag began, and where it is now.
    start: Vec3,
    at: Vec3,
}

/// What the transform gizmo sits on, and how it moves it.
pub(super) struct GizmoTarget {
    pub(super) pose: NodePose3D,
    pub(super) tool: GizmoTool,
    pub(super) space: TransformSpace,
    pub(super) locked: [bool; 3],
    pub(super) rect_bounds: Option<(Vec2, Vec2)>,
}

/// Whether `part` is the handle of an axis `locked` keeps still.
fn locked_part(part: TransformGizmoPart, locked: [bool; 3]) -> bool {
    match part {
        TransformGizmoPart::AxisX | TransformGizmoPart::RotateX | TransformGizmoPart::ScaleX => locked[0],
        TransformGizmoPart::AxisY | TransformGizmoPart::RotateY | TransformGizmoPart::ScaleY => locked[1],
        TransformGizmoPart::AxisZ | TransformGizmoPart::RotateZ | TransformGizmoPart::ScaleZ => locked[2],
        _ => false,
    }
}

impl ViewportRenderer {
    /// The first extension that places the gizmo, and its anchor.
    pub(super) fn gizmo_anchor(&self) -> Option<(usize, WorldViewGizmoAnchor)> {
        let context = self.extension_context();
        self.extensions
            .iter()
            .enumerate()
            .find_map(|(index, extension)| Some((index, extension.gizmo_anchor(&context)?)))
    }

    /// What the gizmo sits on: an extension's anchor, in move mode along the
    /// world axes, or else, while the gizmo shows, the selected node.
    pub(super) fn gizmo_target(&self) -> Option<GizmoTarget> {
        if let Some((_, anchor)) = self.gizmo_anchor() {
            return Some(GizmoTarget {
                pose: NodePose3D::new(anchor.position.to_script(), Quaternion::IDENTITY, Vector3::ONE),
                tool: GizmoTool::Move,
                space: TransformSpace::Global,
                locked: anchor.locked,
                rect_bounds: None,
            });
        }
        if !self.gizmo_visible {
            return None;
        }
        Some(GizmoTarget {
            pose: self.selected_world_pose()?,
            tool: self.gizmo_tool,
            space: self.gizmo_space,
            locked: [false; 3],
            rect_bounds: self.selected_rect_bounds(),
        })
    }

    /// The part of `target` under viewport pixel `(x, y)`; a locked axis's
    /// handle is no part.
    pub(super) fn target_part_at(&self, target: &GizmoTarget, x: f64, y: f64) -> TransformGizmoPart {
        let view_proj_3d = self
            .view_3d
            .as_ref()
            .map(|view| view.view_projection(self.editor_view_pose()));
        let part = self.gizmo_camera().hit_test_part(
            target.pose,
            target.tool,
            target.space,
            target.rect_bounds,
            view_proj_3d,
            x,
            y,
        );
        if locked_part(part, target.locked) {
            TransformGizmoPart::None
        } else {
            part
        }
    }

    /// Grab the gizmo at an extension's anchor when a part of it is under
    /// viewport pixel `(x, y)`.
    pub fn begin_anchor_drag(&mut self, x: f64, y: f64) -> bool {
        let Some((extension, anchor)) = self.gizmo_anchor() else {
            return false;
        };
        let part = self.gizmo_part_at(x, y);
        let start = NodePose3D::new(anchor.position.to_script(), Quaternion::IDENTITY, Vector3::ONE);
        let (snap, pixel_grid_snap_2d) = self.effective_gizmo_snap();
        let camera = self.gizmo_camera();
        let view_proj_3d = self
            .view_3d
            .as_ref()
            .map(|view| view.view_projection(self.editor_view_pose()));
        let cam_view = camera.to_camera_view(view_proj_3d);
        let Some(drag) = TransformDrag::begin(
            GizmoTool::Move,
            part,
            TransformSpace::Global,
            snap,
            pixel_grid_snap_2d,
            Vec2::new(x as f32, y as f32),
            start,
            anchor.position,
            &cam_view,
        )
        .map(|drag| drag.with_gizmo_scale(camera.screen_scale(anchor.position))) else {
            return false;
        };
        self.gizmo_drag = Some((drag, Cell::new(0.0)));
        self.gizmo_active = part;
        self.gizmo_hovered = part;
        self.anchor_drag = Some(AnchorDrag {
            extension,
            locked: anchor.locked,
            start: anchor.position,
            at: anchor.position,
        });
        true
    }

    /// Drag the grabbed anchor gizmo to viewport pixel `(x, y)`: its point
    /// moves, but not along a locked axis, and its extension hears of it.
    pub fn anchor_drag_to(&mut self, x: f64, y: f64) -> WorldViewPointerOutcome {
        let Some(drag) = self.anchor_drag.as_ref() else {
            return WorldViewPointerOutcome::Ignored;
        };
        let moved = self
            .gizmo_drag
            .as_ref()
            .and_then(|(gizmo, delta_angle)| {
                let (pose, angle) = gizmo.evaluate(Vec2::new(x as f32, y as f32), &self.gizmo_camera_view())?;
                delta_angle.set(angle);
                Some(pose)
            })
            .map_or(drag.at, |pose| {
                Vec3::select(BVec3::from_array(drag.locked), drag.start, pose.position.to_glam())
            });
        let extension = drag.extension;
        if let Some(drag) = self.anchor_drag.as_mut() {
            drag.at = moved;
        }
        self.tell_anchor(extension, WorldViewGizmoPhase::Drag, moved)
    }

    /// Let go of the grabbed anchor gizmo where it is or, unless `keep`,
    /// cancel its drag, telling its extension.
    pub fn end_anchor_drag(&mut self, keep: bool) -> WorldViewPointerOutcome {
        let Some(drag) = self.anchor_drag.take() else {
            return WorldViewPointerOutcome::Ignored;
        };
        self.end_gizmo_drag();
        if keep {
            self.tell_anchor(drag.extension, WorldViewGizmoPhase::Release, drag.at)
        } else {
            self.tell_anchor(drag.extension, WorldViewGizmoPhase::Cancel, drag.start)
        }
    }

    fn tell_anchor(&mut self, index: usize, phase: WorldViewGizmoPhase, position: Vec3) -> WorldViewPointerOutcome {
        let mut extensions: Vec<Box<dyn WorldViewExtension>> = std::mem::take(&mut self.extensions);
        let context = self.extension_context();
        let outcome = extensions
            .get_mut(index)
            .map_or(WorldViewPointerOutcome::Ignored, |extension| {
                extension.gizmo_moved(&context, phase, position)
            });
        self.extensions = extensions;
        outcome
    }
}

#[cfg(all(test, feature = "test-support"))]
#[path = "../tests/viewport/gizmo_anchor.rs"]
mod tests;
