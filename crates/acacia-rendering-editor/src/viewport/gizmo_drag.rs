use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{GizmoTool, NodePose2D, NodePose3D, Rect, TransformSpace};
use acacia_gizmos::{
    GizmoAxis, GizmoCameraView, TransformGizmoPart, gizmo_screen_scale, hit_test_transform_gizmo_2d_with_rect,
    hit_test_transform_gizmo_with_rect,
};
use glam::{Mat4, Vec2, Vec3};

/// The camera the scene view draws the gizmo with, which is the camera its
/// handles are grabbed and dragged through. `scale_factor` is the window's
/// viewport pixels per logical pixel, which the gizmo's sizes are in.
pub(super) enum GizmoCamera {
    /// The 3D editor camera: eye, look-at target and vertical FOV, the same
    /// no-roll view the renderer draws with.
    Perspective {
        eye: [f64; 3],
        target: [f64; 3],
        fov: f64,
        width: u32,
        height: u32,
        scale_factor: f32,
    },
    /// The 2D editor camera: the world rect the view shows, Y up, looking
    /// down -Z.
    Flat {
        rect: Rect,
        width: u32,
        height: u32,
        scale_factor: f32,
    },
}

impl GizmoCamera {
    /// Convert into [`GizmoCameraView`] matching the viewport's exact projection when provided.
    pub(super) fn to_camera_view(&self, view_proj_3d: Option<Mat4>) -> GizmoCameraView {
        match *self {
            Self::Flat {
                rect,
                width,
                height,
                scale_factor,
            } => GizmoCameraView::orthographic_2d(
                ((rect.min() + rect.max()) * 0.5).to_glam(),
                rect.height(),
                Vec2::new(width.max(1) as f32, height.max(1) as f32),
            )
            .with_scale_factor(scale_factor),
            Self::Perspective {
                eye,
                target,
                fov,
                width,
                height,
                scale_factor,
            } => {
                let pos = Vec3::from_array(eye.map(|v| v as f32));
                let tgt = Vec3::from_array(target.map(|v| v as f32));
                let size = Vec2::new(width.max(1) as f32, height.max(1) as f32);
                let view = if let Some(vp) = view_proj_3d {
                    let fwd = (tgt - pos).try_normalize().unwrap_or(Vec3::NEG_Z);
                    GizmoCameraView::from_view_proj(pos, fwd, Vec3::Y, vp, size, fov as f32)
                } else {
                    GizmoCameraView::perspective(
                        pos,
                        tgt,
                        Vec3::Y,
                        fov as f32,
                        size,
                        super::camera::EDITOR_CAMERA_NEAR,
                        super::camera::EDITOR_CAMERA_FAR,
                    )
                };
                view.with_scale_factor(scale_factor)
            }
        }
    }

    /// Hit-test the interactive gizmo handle part under viewport pixel `(x, y)`.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn hit_test_part(
        &self,
        pose: NodePose3D,
        tool: GizmoTool,
        space: TransformSpace,
        rect_bounds: Option<(Vec2, Vec2)>,
        view_proj_3d: Option<Mat4>,
        x: f64,
        y: f64,
    ) -> TransformGizmoPart {
        let view = self.to_camera_view(view_proj_3d);
        let cursor = Vec2::new(x as f32, y as f32);
        let rect_size = rect_bounds.map(|(size, _)| size);
        let rect_offset = rect_bounds.map_or(Vec2::ZERO, |(_, offset)| offset);
        match *self {
            Self::Flat { .. } => {
                let rot_2d = pose.rotation.to_glam().to_euler(glam::EulerRot::ZYX).0;
                let pose_2d = NodePose2D::new(
                    pose.position.to_glam().truncate().to_script(),
                    rot_2d,
                    pose.scale.to_glam().truncate().to_script(),
                );
                hit_test_transform_gizmo_2d_with_rect(pose_2d, tool, space, rect_size, rect_offset, &view, cursor)
            }
            Self::Perspective { .. } => {
                hit_test_transform_gizmo_with_rect(pose, tool, space, rect_size, rect_offset, &view, cursor)
            }
        }
    }

    pub(super) fn screen_scale(&self, origin: Vec3) -> f32 {
        match *self {
            Self::Perspective { eye, .. } => gizmo_screen_scale(origin, Vec3::from_array(eye.map(|v| v as f32))),
            Self::Flat {
                rect,
                height,
                scale_factor,
                ..
            } => super::gizmo2d::EDITOR_GIZMO_2D_LENGTH_PX * scale_factor * rect.height() / height.max(1) as f32,
        }
    }
}

pub(super) fn part_to_axis(part: TransformGizmoPart) -> GizmoAxis {
    match part {
        TransformGizmoPart::AxisX | TransformGizmoPart::RotateX | TransformGizmoPart::ScaleX => GizmoAxis::X,
        TransformGizmoPart::AxisY | TransformGizmoPart::RotateY | TransformGizmoPart::ScaleY => GizmoAxis::Y,
        TransformGizmoPart::AxisZ | TransformGizmoPart::RotateZ | TransformGizmoPart::ScaleZ => GizmoAxis::Z,
        _ => GizmoAxis::None,
    }
}

pub(super) fn axis_to_part(axis: GizmoAxis) -> TransformGizmoPart {
    match axis {
        GizmoAxis::X => TransformGizmoPart::AxisX,
        GizmoAxis::Y => TransformGizmoPart::AxisY,
        GizmoAxis::Z => TransformGizmoPart::AxisZ,
        GizmoAxis::None => TransformGizmoPart::None,
    }
}

#[cfg(test)]
#[path = "../tests/viewport/gizmo_drag.rs"]
mod tests;
