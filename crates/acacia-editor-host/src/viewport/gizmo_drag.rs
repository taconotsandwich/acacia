use acacia_gizmos::{
    gizmo_hit_test, gizmo_screen_scale, project_mouse_onto_axis, project_mouse_onto_plane,
    GizmoAxis, GizmoTool,
};
use glam::{Quat, Vec3};

use crate::viewport_contract::TransformValues;

pub(super) struct GizmoCamera {
    pub(super) eye: [f64; 3],
    pub(super) target: [f64; 3],
    pub(super) fov: f64,
    pub(super) width: u32,
    pub(super) height: u32,
}

pub(super) struct GizmoDrag {
    tool: GizmoTool,
    axis: GizmoAxis,
    axis_dir: Vec3,
    /// World-space gizmo origin (the selected node's world position) at start.
    origin: Vec3,
    /// Mouse projection onto the drag axis at start (translate/scale).
    start_axis_point: Vec3,
    /// In-plane mouse angle at start (rotate).
    start_angle: f32,
    /// The selected node's local transform at start.
    start: TransformValues,
    /// On-screen gizmo length at start (scale-tool sensitivity reference).
    gizmo_scale: f32,
}

impl GizmoDrag {
    pub(super) fn begin(
        tool: GizmoTool,
        axis: GizmoAxis,
        x: f64,
        y: f64,
        start: TransformValues,
        origin: Vec3,
        camera: &GizmoCamera,
    ) -> Option<Self> {
        if axis == GizmoAxis::None {
            return None;
        }
        let axis_dir = axis_unit(axis);
        let start_axis_point = project_mouse_onto_axis(
            x,
            y,
            camera.width,
            camera.height,
            camera.eye,
            camera.target,
            camera.fov,
            origin,
            axis_dir,
        );
        let start_angle = match project_mouse_onto_plane(
            x,
            y,
            camera.width,
            camera.height,
            camera.eye,
            camera.target,
            camera.fov,
            origin,
            axis_dir,
        ) {
            Some(point) => angle_in_plane(point - origin, axis_dir),
            None => 0.0,
        };
        let gizmo_scale =
            gizmo_screen_scale(origin, Vec3::from_array(camera.eye.map(|v| v as f32)));
        Some(Self {
            tool,
            axis,
            axis_dir,
            origin,
            start_axis_point,
            start_angle,
            start,
            gizmo_scale,
        })
    }

    pub(super) fn transform_at(
        &self,
        x: f64,
        y: f64,
        camera: &GizmoCamera,
    ) -> Option<TransformValues> {
        let mut result = self.start;
        match self.tool {
            GizmoTool::Move => {
                let cur = project_mouse_onto_axis(
                    x,
                    y,
                    camera.width,
                    camera.height,
                    camera.eye,
                    camera.target,
                    camera.fov,
                    self.origin,
                    self.axis_dir,
                );
                let delta = cur - self.start_axis_point;
                result.position[0] += delta.x;
                result.position[1] += delta.y;
                result.position[2] += delta.z;
            }
            GizmoTool::Scale => {
                let cur = project_mouse_onto_axis(
                    x,
                    y,
                    camera.width,
                    camera.height,
                    camera.eye,
                    camera.target,
                    camera.fov,
                    self.origin,
                    self.axis_dir,
                );
                let moved = (cur - self.start_axis_point).dot(self.axis_dir);
                let factor = (1.0 + moved / self.gizmo_scale.max(1e-3)).max(0.01);
                match self.axis {
                    GizmoAxis::X => result.scale[0] *= factor,
                    GizmoAxis::Y => result.scale[1] *= factor,
                    GizmoAxis::Z => result.scale[2] *= factor,
                    GizmoAxis::None => {}
                }
            }
            GizmoTool::Rotate => {
                let point = project_mouse_onto_plane(
                    x,
                    y,
                    camera.width,
                    camera.height,
                    camera.eye,
                    camera.target,
                    camera.fov,
                    self.origin,
                    self.axis_dir,
                )?;
                let angle = angle_in_plane(point - self.origin, self.axis_dir);
                let delta = angle - self.start_angle;
                let start_rot = Quat::from_array(self.start.rotation);
                let rot = (Quat::from_axis_angle(self.axis_dir, delta) * start_rot).normalize();
                result.rotation = rot.to_array();
            }
        }
        Some(result)
    }
}

pub(super) fn hit_test_axis(origin: Vec3, camera: &GizmoCamera, x: f64, y: f64) -> GizmoAxis {
    gizmo_hit_test(
        origin,
        camera.eye,
        camera.target,
        camera.fov,
        x,
        y,
        camera.width,
        camera.height,
        GizmoTool::Move,
    )
}

fn axis_unit(axis: GizmoAxis) -> Vec3 {
    match axis {
        GizmoAxis::X => Vec3::X,
        GizmoAxis::Y => Vec3::Y,
        GizmoAxis::Z => Vec3::Z,
        GizmoAxis::None => Vec3::ZERO,
    }
}

fn angle_in_plane(v: Vec3, axis: Vec3) -> f32 {
    let reference = if axis.x.abs() < 0.9 { Vec3::X } else { Vec3::Y };
    let u = (reference - axis * reference.dot(axis)).normalize_or_zero();
    let w = axis.cross(u);
    v.dot(w).atan2(v.dot(u))
}
