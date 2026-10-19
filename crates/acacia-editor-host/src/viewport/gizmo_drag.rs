use acacia_gizmos::{
    gizmo_hit_test, gizmo_screen_scale, project_mouse_onto_axis, project_mouse_onto_plane,
    GizmoAxis, GizmoTool,
};
use glam::{Quat, Vec3};

use crate::viewport_contract::TransformValues;

/// The camera the scene view draws the gizmo with, which is the camera its
/// handles are grabbed and dragged through.
pub(super) enum GizmoCamera {
    /// The 3D editor camera: eye, look-at target and vertical FOV, the same
    /// no-roll view the renderer draws with.
    Perspective {
        eye: [f64; 3],
        target: [f64; 3],
        fov: f64,
        width: u32,
        height: u32,
    },
    /// The 2D editor camera: the world rect the view shows, Y up, looking
    /// down -Z. The 2D overlay draws the X and Y handles in screen pixels.
    #[cfg(feature = "editor-package-acacia-rendering2d")]
    Flat {
        rect: acacia_render2d::Rect2,
        width: u32,
        height: u32,
    },
}

/// How close to a drawn 2D handle, in pixels, a click still grabs it; the
/// distance the 3D hit test allows.
#[cfg(feature = "editor-package-acacia-rendering2d")]
const FLAT_HANDLE_GRAB_PX: f64 = 12.0;

impl GizmoCamera {
    /// The handle at viewport pixel `(x, y)` for a gizmo at `origin` with
    /// `tool` active. The 3D view tests its straight axis handles whatever the
    /// tool; the 2D view tests the handles it draws for `tool`: the rotate ring,
    /// or the X and Y arrows.
    #[cfg_attr(
        not(feature = "editor-package-acacia-rendering2d"),
        allow(unused_variables)
    )]
    pub(super) fn hit_test(&self, origin: Vec3, tool: GizmoTool, x: f64, y: f64) -> GizmoAxis {
        match *self {
            Self::Perspective {
                eye,
                target,
                fov,
                width,
                height,
            } => gizmo_hit_test(
                origin,
                eye,
                target,
                fov,
                x,
                y,
                width,
                height,
                GizmoTool::Move,
            ),
            #[cfg(feature = "editor-package-acacia-rendering2d")]
            Self::Flat {
                rect,
                width,
                height,
            } => {
                let Some((sx, sy)) = super::drawing::world_point_to_screen_2d(
                    rect,
                    glam::Vec2::new(origin.x, origin.y),
                    width,
                    height,
                ) else {
                    return GizmoAxis::None;
                };
                let (sx, sy) = (f64::from(sx), f64::from(sy));
                let length = f64::from(super::gizmo_2d::EDITOR_GIZMO_2D_LENGTH_PX);
                if tool == GizmoTool::Rotate {
                    let off_ring = ((x - sx).hypot(y - sy) - length).abs();
                    return if off_ring < FLAT_HANDLE_GRAB_PX {
                        GizmoAxis::Z
                    } else {
                        GizmoAxis::None
                    };
                }
                let handles = [
                    (GizmoAxis::X, (sx + length, sy)),
                    (GizmoAxis::Y, (sx, sy - length)),
                ];
                let mut best = (GizmoAxis::None, FLAT_HANDLE_GRAB_PX);
                for (axis, end) in handles {
                    let distance = segment_distance((x, y), (sx, sy), end);
                    if distance < best.1 {
                        best = (axis, distance);
                    }
                }
                best.0
            }
        }
    }

    /// The point on the line through `origin` along `axis` the cursor at
    /// `(x, y)` is closest to.
    fn project_onto_axis(&self, x: f64, y: f64, origin: Vec3, axis: Vec3) -> Vec3 {
        match *self {
            Self::Perspective {
                eye,
                target,
                fov,
                width,
                height,
            } => project_mouse_onto_axis(x, y, width, height, eye, target, fov, origin, axis),
            #[cfg(feature = "editor-package-acacia-rendering2d")]
            Self::Flat {
                rect,
                width,
                height,
            } => {
                let point = flat_point(rect, width, height, x, y, origin.z);
                origin + axis * (point - origin).dot(axis)
            }
        }
    }

    /// Where the cursor ray at `(x, y)` meets the plane through `origin`
    /// with `normal`, or `None` when the ray runs along the plane.
    fn project_onto_plane(&self, x: f64, y: f64, origin: Vec3, normal: Vec3) -> Option<Vec3> {
        match *self {
            Self::Perspective {
                eye,
                target,
                fov,
                width,
                height,
            } => project_mouse_onto_plane(x, y, width, height, eye, target, fov, origin, normal),
            #[cfg(feature = "editor-package-acacia-rendering2d")]
            Self::Flat {
                rect,
                width,
                height,
            } => {
                if normal.z.abs() < 1e-6 {
                    return None;
                }
                let start = flat_point(rect, width, height, x, y, 0.0);
                let t = (origin - start).dot(normal) / normal.z;
                Some(start + Vec3::Z * t)
            }
        }
    }

    /// The world length of the drawn handles for a gizmo at `origin`.
    fn screen_scale(&self, origin: Vec3) -> f32 {
        match *self {
            Self::Perspective { eye, .. } => {
                gizmo_screen_scale(origin, Vec3::from_array(eye.map(|v| v as f32)))
            }
            #[cfg(feature = "editor-package-acacia-rendering2d")]
            Self::Flat { rect, height, .. } => {
                super::gizmo_2d::EDITOR_GIZMO_2D_LENGTH_PX * rect.height() / height.max(1) as f32
            }
        }
    }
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
        let start_axis_point = camera.project_onto_axis(x, y, origin, axis_dir);
        let start_angle = match camera.project_onto_plane(x, y, origin, axis_dir) {
            Some(point) => angle_in_plane(point - origin, axis_dir),
            None => 0.0,
        };
        let gizmo_scale = camera.screen_scale(origin);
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
                let cur = camera.project_onto_axis(x, y, self.origin, self.axis_dir);
                let delta = cur - self.start_axis_point;
                result.position[0] += delta.x;
                result.position[1] += delta.y;
                result.position[2] += delta.z;
            }
            GizmoTool::Scale => {
                let cur = camera.project_onto_axis(x, y, self.origin, self.axis_dir);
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
                let point = camera.project_onto_plane(x, y, self.origin, self.axis_dir)?;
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

/// Distance in pixels from `point` to the segment `start`..`end`.
#[cfg(feature = "editor-package-acacia-rendering2d")]
fn segment_distance(point: (f64, f64), start: (f64, f64), end: (f64, f64)) -> f64 {
    let (dx, dy) = (end.0 - start.0, end.1 - start.1);
    let length_sq = dx * dx + dy * dy;
    let t = if length_sq < 1e-12 {
        0.0
    } else {
        (((point.0 - start.0) * dx + (point.1 - start.1) * dy) / length_sq).clamp(0.0, 1.0)
    };
    let (cx, cy) = (start.0 + t * dx, start.1 + t * dy);
    ((point.0 - cx).powi(2) + (point.1 - cy).powi(2)).sqrt()
}

/// The world point under viewport pixel `(x, y)` at depth `z` in a 2D view
/// of `rect`.
#[cfg(feature = "editor-package-acacia-rendering2d")]
fn flat_point(
    rect: acacia_render2d::Rect2,
    width: u32,
    height: u32,
    x: f64,
    y: f64,
    z: f32,
) -> Vec3 {
    Vec3::new(
        rect.min.x + x as f32 / width.max(1) as f32 * rect.width(),
        rect.max.y - y as f32 / height.max(1) as f32 * rect.height(),
        z,
    )
}
