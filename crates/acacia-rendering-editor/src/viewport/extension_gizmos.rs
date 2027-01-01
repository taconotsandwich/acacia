use acacia_core::engine::{ToScript, script_slice};
use acacia_core::{Color, NodePose3D, Quaternion, Vector3};
use acacia_editor_protocol::viewport::{GizmoMarkerShape as ProtocolGizmoMarkerShape, GizmoShape};
use acacia_editor_theme::viewport::{SCRIPT_GIZMO_POINT_SIZE_PX, rgba_f32};
use acacia_gizmos::{GizmoDepthMode, GizmoGroup, GizmoMarkerShape, Gizmos3D};
use glam::{Quat, Vec2, Vec3};

use super::ViewportRenderer;

/// Default logical pixel size for deferred gizmo text labels.
const GIZMO_LABEL_FONT_PX: f32 = 12.0;

impl ViewportRenderer {
    /// Replace the shapes edit-mode gizmo drawers drew. They queue into
    /// `Gizmos3D` on the next editor frame this renderer draws.
    pub fn set_extension_gizmos(&mut self, shapes: Vec<GizmoShape>) {
        self.extension_gizmos = shapes;
    }

    /// Queue the gizmo drawers' shapes into [`Gizmos3D`]: depth-tested
    /// against the 3D world in the 3D view, or drawn on top in the 2D view.
    /// Skipped during a frame override. Immediate draws clear after each frame.
    pub(super) fn queue_extension_gizmos(&mut self) {
        if self.extension_gizmos.is_empty() || self.frame_override.is_some() {
            return;
        }
        let depth_mode = if self.editor_2d_view_rect().is_some() {
            GizmoDepthMode::Overlay
        } else {
            GizmoDepthMode::DepthTested
        };
        let scale = self.scale_factor as f32;
        let axes_colors = self.palette().axes().map(|token| {
            let [r, g, b, a] = rgba_f32(token);
            acacia_core::engine::color(r, g, b, a)
        });
        let Self {
            app, extension_gizmos, ..
        } = self;
        let Some(mut gizmos) = app.world.get_resource_mut::<Gizmos3D>() else {
            return;
        };
        let mut scoped = gizmos.with_group(GizmoGroup::EDITOR_HANDLES);
        let mut scoped = scoped.with_depth_mode(depth_mode);
        for shape in extension_gizmos.iter() {
            match shape {
                &GizmoShape::Line { from, to, color } => {
                    scoped.line(Vector3::from_array(from), Vector3::from_array(to), color_of(color));
                }
                &GizmoShape::WireCube { center, size, color } => {
                    scoped.wire_box(
                        NodePose3D::new(Vector3::from_array(center), Quaternion::IDENTITY, Vector3::ONE),
                        Vector3::from_array(size),
                        color_of(color),
                    );
                }
                &GizmoShape::WireBox {
                    center,
                    rotation,
                    size,
                    color,
                } => {
                    scoped.wire_box(
                        NodePose3D::new(
                            Vector3::from_array(center),
                            normalize_quat(rotation).to_script(),
                            Vector3::ONE,
                        ),
                        Vector3::from_array(size),
                        color_of(color),
                    );
                }
                &GizmoShape::Box {
                    center,
                    rotation,
                    size,
                    color,
                } => {
                    scoped.box_filled(
                        NodePose3D::new(
                            Vector3::from_array(center),
                            normalize_quat(rotation).to_script(),
                            Vector3::ONE,
                        ),
                        Vector3::from_array(size),
                        color_of(color),
                    );
                }
                &GizmoShape::WireSphere { center, radius, color } => {
                    scoped.wire_sphere(Vector3::from_array(center), radius, color_of(color));
                }
                &GizmoShape::Sphere { center, radius, color } => {
                    scoped.sphere_filled(Vector3::from_array(center), radius, color_of(color));
                }
                &GizmoShape::WireDisc {
                    center,
                    normal,
                    radius,
                    color,
                } => {
                    scoped.circle(
                        Vector3::from_array(center),
                        Vector3::from_array(normal),
                        radius,
                        color_of(color),
                    );
                }
                &GizmoShape::WireRect {
                    center,
                    rotation,
                    size,
                    color,
                } => {
                    let center = Vec3::from_array(center);
                    let rotation = normalize_quat(rotation);
                    let half = Vec2::from_array(size) * 0.5;
                    let corners = [
                        Vec3::new(-half.x, -half.y, 0.0),
                        Vec3::new(half.x, -half.y, 0.0),
                        Vec3::new(half.x, half.y, 0.0),
                        Vec3::new(-half.x, half.y, 0.0),
                    ]
                    .map(|corner| center + rotation * corner);
                    scoped.polyline(script_slice(&corners), true, color_of(color));
                }
                &GizmoShape::Point { position, color } => {
                    scoped.marker(
                        Vector3::from_array(position),
                        SCRIPT_GIZMO_POINT_SIZE_PX * scale,
                        GizmoMarkerShape::Square,
                        color_of(color),
                    );
                }
                &GizmoShape::Arrow {
                    from,
                    to,
                    head_size,
                    color,
                } => {
                    scoped.arrow(
                        Vector3::from_array(from),
                        Vector3::from_array(to),
                        head_size,
                        color_of(color),
                    );
                }
                &GizmoShape::Arc {
                    center,
                    normal,
                    from_dir,
                    radius,
                    angle,
                    color,
                } => {
                    scoped.arc(
                        Vector3::from_array(center),
                        Vector3::from_array(normal),
                        Vector3::from_array(from_dir),
                        radius,
                        angle,
                        color_of(color),
                    );
                }
                &GizmoShape::Capsule {
                    center,
                    rotation,
                    radius,
                    height,
                    color,
                } => {
                    let half_cyl = (height * 0.5 - radius).max(0.0);
                    scoped.capsule(
                        NodePose3D::new(
                            Vector3::from_array(center),
                            normalize_quat(rotation).to_script(),
                            Vector3::ONE,
                        ),
                        radius,
                        half_cyl,
                        color_of(color),
                    );
                }
                &GizmoShape::Cylinder {
                    center,
                    rotation,
                    radius,
                    height,
                    color,
                } => {
                    scoped.cylinder(
                        NodePose3D::new(
                            Vector3::from_array(center),
                            normalize_quat(rotation).to_script(),
                            Vector3::ONE,
                        ),
                        radius,
                        height * 0.5,
                        color_of(color),
                    );
                }
                &GizmoShape::Cone {
                    tip,
                    direction,
                    radius,
                    height,
                    color,
                } => {
                    let angle_rad = 2.0 * (radius / height.max(1e-6)).atan();
                    scoped.cone(
                        Vector3::from_array(tip),
                        Vector3::from_array(direction),
                        height,
                        angle_rad,
                        color_of(color),
                    );
                }
                GizmoShape::Polyline { points, closed, color } => {
                    let world_points: Vec<Vec3> = points.iter().copied().map(Vec3::from_array).collect();
                    scoped.polyline(script_slice(&world_points), *closed, color_of(*color));
                }
                &GizmoShape::Cross { center, length, color } => {
                    scoped.cross(Vector3::from_array(center), length, color_of(color));
                }
                &GizmoShape::Axes {
                    origin,
                    rotation,
                    length,
                } => {
                    let origin = Vec3::from_array(origin);
                    let rotation = normalize_quat(rotation);
                    let head = (length * 0.18).max(0.05);
                    for (axis, color) in [Vec3::X, Vec3::Y, Vec3::Z].into_iter().zip(axes_colors) {
                        scoped.arrow(
                            origin.to_script(),
                            (origin + rotation * (axis * length)).to_script(),
                            head,
                            color,
                        );
                    }
                }
                &GizmoShape::Marker {
                    position,
                    size_px,
                    shape,
                    color,
                } => {
                    scoped.marker(
                        Vector3::from_array(position),
                        size_px * scale,
                        marker_shape(shape),
                        color_of(color),
                    );
                }
                GizmoShape::Label {
                    position,
                    text,
                    size_px,
                    color,
                } => {
                    scoped.label(
                        Vector3::from_array(*position),
                        text.clone(),
                        color_of(*color),
                        size_px.unwrap_or(GIZMO_LABEL_FONT_PX) * scale,
                    );
                }
            }
        }
    }
}

fn color_of(rgba: [f32; 4]) -> Color {
    acacia_core::engine::color(rgba[0], rgba[1], rgba[2], rgba[3])
}

fn normalize_quat(rotation: [f32; 4]) -> Quat {
    let q = Quat::from_array(rotation);
    if q.length_squared() > 0.0 {
        q.normalize()
    } else {
        Quat::IDENTITY
    }
}

fn marker_shape(shape: ProtocolGizmoMarkerShape) -> GizmoMarkerShape {
    match shape {
        ProtocolGizmoMarkerShape::Dot => GizmoMarkerShape::Dot,
        ProtocolGizmoMarkerShape::Ring => GizmoMarkerShape::Ring,
        ProtocolGizmoMarkerShape::Diamond => GizmoMarkerShape::Diamond,
        ProtocolGizmoMarkerShape::Cross => GizmoMarkerShape::Cross,
        ProtocolGizmoMarkerShape::Square => GizmoMarkerShape::Square,
        ProtocolGizmoMarkerShape::SquareOutline => GizmoMarkerShape::SquareOutline,
    }
}
