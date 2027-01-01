//! Reusable 2D and 3D zone boundary and world-unit falloff gizmo geometry.

use std::f32::consts::TAU;

use acacia_editor_protocol::viewport::GizmoDepthMode;
use acacia_editor_theme::viewport::{ViewportPalette, ZONE_FALLOFF_ALPHA, rgba_u8};
use acacia_zone::{PlacedZone2D, PlacedZone3D, ZoneError, ZoneGeometry2D, ZoneGeometry3D, ZoneShape2D, ZoneShape3D};
use glam::{Mat2, Quat, Vec2, Vec3};

use super::hull::{convex_hull_edges, marching_squares_2d};

/// RGBA color array in normalized `0.0..=1.0` linear/sRGB channels.
pub type GizmoColor = [f32; 4];

const PALETTE: ViewportPalette = ViewportPalette::from_theme();

/// An opaque viewport color token in normalized channels.
const fn token(color: acacia_editor_theme::Rgba8) -> GizmoColor {
    let [red, green, blue, _] = rgba_u8(color);
    [red as f32 / 255.0, green as f32 / 255.0, blue as f32 / 255.0, 1.0]
}

/// A zone's boundary, and a global zone's marker, in the viewport's accent.
pub const BOUNDARY_COLOR: GizmoColor = token(PALETTE.accent);
/// The falloff band: the accent at `ZONE_FALLOFF_ALPHA`.
pub const FALLOFF_COLOR: GizmoColor = {
    let [red, green, blue, _] = BOUNDARY_COLOR;
    [red, green, blue, ZONE_FALLOFF_ALPHA]
};
/// The hard edge inside the falloff band and the edit handles, in the
/// viewport's text color.
pub const HARD_EDGE_COLOR: GizmoColor = token(PALETTE.text);
pub const GLOBAL_COLOR: GizmoColor = BOUNDARY_COLOR;
pub const HANDLE_COLOR: GizmoColor = HARD_EDGE_COLOR;

/// Abstract gizmo draw primitive emitted by reusable zone gizmo builders.
#[derive(Clone, Debug, PartialEq)]
pub enum GizmoPrimitive {
    Line {
        from: [f32; 3],
        to: [f32; 3],
        color: GizmoColor,
        depth_mode: GizmoDepthMode,
    },
    WireBox {
        center: [f32; 3],
        rotation: Option<[f32; 4]>,
        size: [f32; 3],
        color: GizmoColor,
        depth_mode: GizmoDepthMode,
    },
    WireSphere {
        center: [f32; 3],
        rotation: [f32; 4],
        radius: f32,
        color: GizmoColor,
        depth_mode: GizmoDepthMode,
    },
    WireDisc {
        center: [f32; 3],
        normal: [f32; 3],
        radius: f32,
        color: GizmoColor,
        depth_mode: GizmoDepthMode,
    },
    ScreenSquare {
        at: [f32; 3],
        pixels: f32,
        color: GizmoColor,
    },
}

/// Complete 2D gizmo geometry containing boundary primitives and optional falloff contour.
#[derive(Clone, Debug, PartialEq)]
pub struct ZoneGizmo2D {
    pub is_global: bool,
    pub has_falloff: bool,
    pub primitives: Vec<GizmoPrimitive>,
    pub boundary_segments: Vec<(Vec2, Vec2)>,
    pub falloff_segments: Vec<(Vec2, Vec2)>,
}

/// Complete 3D gizmo geometry containing boundary primitives and optional falloff shell.
#[derive(Clone, Debug, PartialEq)]
pub struct ZoneGizmo3D {
    pub is_global: bool,
    pub has_falloff: bool,
    pub primitives: Vec<GizmoPrimitive>,
    pub boundary_segments: Vec<(Vec3, Vec3)>,
    pub falloff_segments: Vec<(Vec3, Vec3)>,
}

/// Builds 2D boundary + world-unit `blend_distance` falloff gizmo geometry using
/// exact `ZoneGeometry2D` placement (translation, rotation, and scale).
pub fn build_zone_2d_gizmos(
    shape: &ZoneShape2D,
    translation: Vec2,
    rotation: f32,
    scale: Vec2,
    blend_distance: f32,
    z_plane: f32,
) -> Result<ZoneGizmo2D, ZoneError> {
    let geometry = ZoneGeometry2D::prepare(shape, translation, rotation, scale)?;
    let placed = geometry.to_placed();
    let falloff = blend_distance.max(0.0);
    let has_falloff = falloff > 0.0 && !geometry.is_global();
    let mut primitives = Vec::new();
    let mut boundary_segments = Vec::new();
    let mut falloff_segments = Vec::new();

    match placed {
        PlacedZone2D::Global => {
            let r = 0.75_f32;
            let corners = [
                translation + Vec2::new(r, 0.0),
                translation + Vec2::new(0.0, r),
                translation + Vec2::new(-r, 0.0),
                translation + Vec2::new(0.0, -r),
            ];
            for i in 0..4 {
                let seg = (corners[i], corners[(i + 1) % 4]);
                boundary_segments.push(seg);
                push_line_2d(
                    &mut primitives,
                    seg.0,
                    seg.1,
                    z_plane,
                    GLOBAL_COLOR,
                    GizmoDepthMode::Overlay,
                );
            }
            push_line_2d(
                &mut primitives,
                translation - Vec2::X * (r * 1.3),
                translation + Vec2::X * (r * 1.3),
                z_plane,
                GLOBAL_COLOR,
                GizmoDepthMode::Overlay,
            );
            push_line_2d(
                &mut primitives,
                translation - Vec2::Y * (r * 1.3),
                translation + Vec2::Y * (r * 1.3),
                z_plane,
                GLOBAL_COLOR,
                GizmoDepthMode::Overlay,
            );
        }
        PlacedZone2D::Rect {
            translation: center_arr,
            rotation: rot,
            half_extents: he_arr,
        } => {
            let center = Vec2::from_array(center_arr);
            let half = Vec2::from_array(he_arr);
            let mat = Mat2::from_angle(rot);
            let local_corners = [
                Vec2::new(-half.x, -half.y),
                Vec2::new(half.x, -half.y),
                Vec2::new(half.x, half.y),
                Vec2::new(-half.x, half.y),
            ];
            for i in 0..4 {
                let a = center + mat * local_corners[i];
                let b = center + mat * local_corners[(i + 1) % 4];
                boundary_segments.push((a, b));
                push_line_2d(&mut primitives, a, b, z_plane, BOUNDARY_COLOR, GizmoDepthMode::Overlay);
            }
            if has_falloff {
                append_rounded_rect_2d(
                    center,
                    rot,
                    half,
                    falloff,
                    z_plane,
                    &mut falloff_segments,
                    &mut primitives,
                );
            } else {
                append_zero_falloff_ticks_2d(center, rot, half, z_plane, &mut primitives);
            }
        }
        PlacedZone2D::Circle {
            translation: center_arr,
            radius,
        } => {
            let center = Vec2::from_array(center_arr);
            append_circle_2d(
                center,
                radius,
                z_plane,
                BOUNDARY_COLOR,
                &mut boundary_segments,
                &mut primitives,
            );
            if has_falloff {
                append_circle_2d(
                    center,
                    radius + falloff,
                    z_plane,
                    FALLOFF_COLOR,
                    &mut falloff_segments,
                    &mut primitives,
                );
            }
        }
        PlacedZone2D::Capsule {
            translation: center_arr,
            rotation: rot,
            radius,
            half_height,
        } => {
            let center = Vec2::from_array(center_arr);
            let spec = Capsule2DParams {
                center,
                rot,
                radius,
                half_height,
                z: z_plane,
                color: BOUNDARY_COLOR,
            };
            append_capsule_2d(spec, &mut boundary_segments, &mut primitives);
            if has_falloff {
                append_capsule_2d(
                    Capsule2DParams {
                        radius: radius + falloff,
                        color: FALLOFF_COLOR,
                        ..spec
                    },
                    &mut falloff_segments,
                    &mut primitives,
                );
            }
        }
        PlacedZone2D::Polygon { .. } => {
            geometry.for_each_polygon_edge(|a, b| {
                boundary_segments.push((a, b));
                push_line_2d(&mut primitives, a, b, z_plane, BOUNDARY_COLOR, GizmoDepthMode::Overlay);
            });
            if has_falloff && let Some(bounds) = geometry.bounds() {
                let pad = falloff + 0.15 * (bounds.max - bounds.min).length().max(1.0);
                let min = bounds.min - Vec2::splat(pad);
                let max = bounds.max + Vec2::splat(pad);
                let iso = marching_squares_2d(min, max, 56, 56, falloff, |p| geometry.project(p).distance);
                for (a, b) in iso {
                    falloff_segments.push((a, b));
                    push_line_2d(&mut primitives, a, b, z_plane, FALLOFF_COLOR, GizmoDepthMode::Overlay);
                }
            }
        }
    }

    Ok(ZoneGizmo2D {
        is_global: geometry.is_global(),
        has_falloff,
        primitives,
        boundary_segments,
        falloff_segments,
    })
}

/// Builds 3D boundary + world-unit `blend_distance` falloff gizmo geometry using
/// exact `ZoneGeometry3D` placement (translation, rotation, and scale).
pub fn build_zone_3d_gizmos(
    shape: &ZoneShape3D,
    translation: Vec3,
    rotation: Quat,
    scale: Vec3,
    blend_distance: f32,
) -> Result<ZoneGizmo3D, ZoneError> {
    let geometry = ZoneGeometry3D::prepare(shape, translation, rotation, scale)?;
    let placed = geometry.to_placed();
    let falloff = blend_distance.max(0.0);
    let has_falloff = falloff > 0.0 && !geometry.is_global();
    let mut primitives = Vec::new();
    let mut boundary_segments = Vec::new();
    let mut falloff_segments = Vec::new();

    match placed {
        PlacedZone3D::Global => {
            let r = 0.75_f32;
            for normal in [Vec3::X, Vec3::Y, Vec3::Z] {
                primitives.push(GizmoPrimitive::WireDisc {
                    center: translation.to_array(),
                    normal: normal.to_array(),
                    radius: r,
                    color: GLOBAL_COLOR,
                    depth_mode: GizmoDepthMode::Overlay,
                });
                let a = translation - normal * (r * 1.25);
                let b = translation + normal * (r * 1.25);
                boundary_segments.push((a, b));
                push_line_3d(&mut primitives, a, b, GLOBAL_COLOR, GizmoDepthMode::Overlay);
            }
        }
        PlacedZone3D::Box {
            translation: center_arr,
            rotation: rot_arr,
            half_extents: he_arr,
        } => {
            let center = Vec3::from_array(center_arr);
            let rot = Quat::from_array(rot_arr);
            let half = Vec3::from_array(he_arr);
            primitives.push(GizmoPrimitive::WireBox {
                center: center_arr,
                rotation: Some(rot_arr),
                size: (half * 2.0).to_array(),
                color: BOUNDARY_COLOR,
                depth_mode: GizmoDepthMode::Overlay,
            });
            append_box_edges_3d(center, rot, half, BOUNDARY_COLOR, &mut boundary_segments);
            if has_falloff {
                append_rounded_box_falloff_3d(center, rot, half, falloff, &mut falloff_segments, &mut primitives);
            } else {
                append_zero_falloff_ticks_3d(center, rot, half, &mut primitives);
            }
        }
        PlacedZone3D::Sphere {
            translation: center_arr,
            radius,
        } => {
            let center = Vec3::from_array(center_arr);
            primitives.push(GizmoPrimitive::WireSphere {
                center: center_arr,
                rotation: Quat::IDENTITY.to_array(),
                radius,
                color: BOUNDARY_COLOR,
                depth_mode: GizmoDepthMode::Overlay,
            });
            append_sphere_rings_3d(center, Quat::IDENTITY, radius, &mut boundary_segments);
            if has_falloff {
                primitives.push(GizmoPrimitive::WireSphere {
                    center: center_arr,
                    rotation: Quat::IDENTITY.to_array(),
                    radius: radius + falloff,
                    color: FALLOFF_COLOR,
                    depth_mode: GizmoDepthMode::Overlay,
                });
                append_sphere_rings_3d(center, Quat::IDENTITY, radius + falloff, &mut falloff_segments);
            }
        }
        PlacedZone3D::Capsule {
            translation: center_arr,
            rotation: rot_arr,
            radius,
            half_height,
        } => {
            let center = Vec3::from_array(center_arr);
            let rot = Quat::from_array(rot_arr);
            append_capsule_3d(
                center,
                rot,
                radius,
                half_height,
                BOUNDARY_COLOR,
                &mut boundary_segments,
                &mut primitives,
            );
            if has_falloff {
                append_capsule_3d(
                    center,
                    rot,
                    radius + falloff,
                    half_height,
                    FALLOFF_COLOR,
                    &mut falloff_segments,
                    &mut primitives,
                );
            }
        }
        PlacedZone3D::Cylinder {
            translation: center_arr,
            rotation: rot_arr,
            radius,
            half_height,
        } => {
            let center = Vec3::from_array(center_arr);
            let rot = Quat::from_array(rot_arr);
            append_cylinder_3d(
                center,
                rot,
                radius,
                half_height,
                BOUNDARY_COLOR,
                &mut boundary_segments,
                &mut primitives,
            );
            if has_falloff {
                append_cylinder_falloff_3d(
                    center,
                    rot,
                    radius,
                    half_height,
                    falloff,
                    &mut falloff_segments,
                    &mut primitives,
                );
            }
        }
        PlacedZone3D::ConvexHull {
            translation: center_arr,
            rotation: rot_arr,
            points,
        } => {
            let center = Vec3::from_array(center_arr);
            let rot = Quat::from_array(rot_arr);
            let local_pts: Vec<Vec3> = points.iter().map(|&p| Vec3::from_array(p)).collect();
            for (la, lb) in convex_hull_edges(&local_pts) {
                let wa = center + rot * la;
                let wb = center + rot * lb;
                boundary_segments.push((wa, wb));
                push_line_3d(&mut primitives, wa, wb, BOUNDARY_COLOR, GizmoDepthMode::Overlay);
            }
            if has_falloff && let Some(bounds) = geometry.bounds() {
                append_hull_falloff_slices_3d(
                    &geometry,
                    bounds.min,
                    bounds.max,
                    center,
                    falloff,
                    &mut falloff_segments,
                    &mut primitives,
                );
            }
        }
    }

    Ok(ZoneGizmo3D {
        is_global: geometry.is_global(),
        has_falloff,
        primitives,
        boundary_segments,
        falloff_segments,
    })
}

fn push_line_2d(
    out: &mut Vec<GizmoPrimitive>,
    a: Vec2,
    b: Vec2,
    z: f32,
    color: GizmoColor,
    depth_mode: GizmoDepthMode,
) {
    out.push(GizmoPrimitive::Line {
        from: [a.x, a.y, z],
        to: [b.x, b.y, z],
        color,
        depth_mode,
    });
}

fn push_line_3d(out: &mut Vec<GizmoPrimitive>, a: Vec3, b: Vec3, color: GizmoColor, depth_mode: GizmoDepthMode) {
    out.push(GizmoPrimitive::Line {
        from: a.to_array(),
        to: b.to_array(),
        color,
        depth_mode,
    });
}

fn append_circle_2d(
    center: Vec2,
    radius: f32,
    z: f32,
    color: GizmoColor,
    segments: &mut Vec<(Vec2, Vec2)>,
    primitives: &mut Vec<GizmoPrimitive>,
) {
    primitives.push(GizmoPrimitive::WireDisc {
        center: [center.x, center.y, z],
        normal: [0.0, 0.0, 1.0],
        radius,
        color,
        depth_mode: GizmoDepthMode::Overlay,
    });
    let steps = 40;
    for i in 0..steps {
        let a0 = (i as f32 / steps as f32) * TAU;
        let a1 = ((i + 1) as f32 / steps as f32) * TAU;
        let p0 = center + Vec2::new(a0.cos(), a0.sin()) * radius;
        let p1 = center + Vec2::new(a1.cos(), a1.sin()) * radius;
        segments.push((p0, p1));
    }
}

fn append_rounded_rect_2d(
    center: Vec2,
    rot: f32,
    half: Vec2,
    falloff: f32,
    z: f32,
    segments: &mut Vec<(Vec2, Vec2)>,
    primitives: &mut Vec<GizmoPrimitive>,
) {
    let mat = Mat2::from_angle(rot);
    let edges = [
        (
            Vec2::new(-half.x, -half.y - falloff),
            Vec2::new(half.x, -half.y - falloff),
        ),
        (
            Vec2::new(half.x + falloff, -half.y),
            Vec2::new(half.x + falloff, half.y),
        ),
        (
            Vec2::new(half.x, half.y + falloff),
            Vec2::new(-half.x, half.y + falloff),
        ),
        (
            Vec2::new(-half.x - falloff, half.y),
            Vec2::new(-half.x - falloff, -half.y),
        ),
    ];
    for (la, lb) in edges {
        let a = center + mat * la;
        let b = center + mat * lb;
        segments.push((a, b));
        push_line_2d(primitives, a, b, z, FALLOFF_COLOR, GizmoDepthMode::Overlay);
    }
    let corners = [
        (Vec2::new(half.x, -half.y), -TAU * 0.25, 0.0),
        (Vec2::new(half.x, half.y), 0.0, TAU * 0.25),
        (Vec2::new(-half.x, half.y), TAU * 0.25, TAU * 0.5),
        (Vec2::new(-half.x, -half.y), TAU * 0.5, TAU * 0.75),
    ];
    for (corner, start, end) in corners {
        let steps = 8;
        for i in 0..steps {
            let t0 = start + (end - start) * (i as f32 / steps as f32);
            let t1 = start + (end - start) * ((i + 1) as f32 / steps as f32);
            let a = center + mat * (corner + Vec2::new(t0.cos(), t0.sin()) * falloff);
            let b = center + mat * (corner + Vec2::new(t1.cos(), t1.sin()) * falloff);
            segments.push((a, b));
            push_line_2d(primitives, a, b, z, FALLOFF_COLOR, GizmoDepthMode::Overlay);
        }
    }
}

fn append_zero_falloff_ticks_2d(center: Vec2, rot: f32, half: Vec2, z: f32, primitives: &mut Vec<GizmoPrimitive>) {
    let mat = Mat2::from_angle(rot);
    let tick = (half.min_element() * 0.15).clamp(0.05, 0.2);
    for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)] {
        let c = Vec2::new(half.x * sx, half.y * sy);
        push_line_2d(
            primitives,
            center + mat * c,
            center + mat * (c + Vec2::new(-sx * tick, -sy * tick)),
            z,
            HARD_EDGE_COLOR,
            GizmoDepthMode::Overlay,
        );
    }
}

#[derive(Clone, Copy)]
struct Capsule2DParams {
    center: Vec2,
    rot: f32,
    radius: f32,
    half_height: f32,
    z: f32,
    color: GizmoColor,
}

fn append_capsule_2d(params: Capsule2DParams, segments: &mut Vec<(Vec2, Vec2)>, primitives: &mut Vec<GizmoPrimitive>) {
    let Capsule2DParams {
        center,
        rot,
        radius,
        half_height,
        z,
        color,
    } = params;
    let mat = Mat2::from_angle(rot);
    let rails = [
        (Vec2::new(-radius, -half_height), Vec2::new(-radius, half_height)),
        (Vec2::new(radius, -half_height), Vec2::new(radius, half_height)),
    ];
    for (la, lb) in rails {
        let a = center + mat * la;
        let b = center + mat * lb;
        segments.push((a, b));
        push_line_2d(primitives, a, b, z, color, GizmoDepthMode::Overlay);
    }
    let steps = 16;
    for (cy, start, end) in [(half_height, 0.0_f32, TAU * 0.5), (-half_height, TAU * 0.5, TAU)] {
        for i in 0..steps {
            let a0 = start + (end - start) * (i as f32 / steps as f32);
            let a1 = start + (end - start) * ((i + 1) as f32 / steps as f32);
            let p0 = center + mat * Vec2::new(a0.cos() * radius, cy + a0.sin() * radius);
            let p1 = center + mat * Vec2::new(a1.cos() * radius, cy + a1.sin() * radius);
            segments.push((p0, p1));
            push_line_2d(primitives, p0, p1, z, color, GizmoDepthMode::Overlay);
        }
    }
}

fn append_box_edges_3d(center: Vec3, rot: Quat, half: Vec3, _color: GizmoColor, out: &mut Vec<(Vec3, Vec3)>) {
    let corners = [
        Vec3::new(-half.x, -half.y, -half.z),
        Vec3::new(half.x, -half.y, -half.z),
        Vec3::new(half.x, half.y, -half.z),
        Vec3::new(-half.x, half.y, -half.z),
        Vec3::new(-half.x, -half.y, half.z),
        Vec3::new(half.x, -half.y, half.z),
        Vec3::new(half.x, half.y, half.z),
        Vec3::new(-half.x, half.y, half.z),
    ]
    .map(|v| center + rot * v);
    for (a, b) in [
        (0, 1),
        (1, 2),
        (2, 3),
        (3, 0),
        (4, 5),
        (5, 6),
        (6, 7),
        (7, 4),
        (0, 4),
        (1, 5),
        (2, 6),
        (3, 7),
    ] {
        out.push((corners[a], corners[b]));
    }
}

fn append_rounded_box_falloff_3d(
    center: Vec3,
    rot: Quat,
    half: Vec3,
    falloff: f32,
    segments: &mut Vec<(Vec3, Vec3)>,
    primitives: &mut Vec<GizmoPrimitive>,
) {
    let faces = [
        (Vec3::X, half.x + falloff, half.y, half.z, Vec3::Y, Vec3::Z),
        (-Vec3::X, half.x + falloff, half.y, half.z, Vec3::Y, Vec3::Z),
        (Vec3::Y, half.y + falloff, half.x, half.z, Vec3::X, Vec3::Z),
        (-Vec3::Y, half.y + falloff, half.x, half.z, Vec3::X, Vec3::Z),
        (Vec3::Z, half.z + falloff, half.x, half.y, Vec3::X, Vec3::Y),
        (-Vec3::Z, half.z + falloff, half.x, half.y, Vec3::X, Vec3::Y),
    ];
    for (axis, offset, eu, ev, u_axis, v_axis) in faces {
        let fc = axis * offset;
        let pts = [
            fc - u_axis * eu - v_axis * ev,
            fc + u_axis * eu - v_axis * ev,
            fc + u_axis * eu + v_axis * ev,
            fc - u_axis * eu + v_axis * ev,
        ];
        for i in 0..4 {
            let a = center + rot * pts[i];
            let b = center + rot * pts[(i + 1) % 4];
            segments.push((a, b));
            push_line_3d(primitives, a, b, FALLOFF_COLOR, GizmoDepthMode::Overlay);
        }
    }
    let signs = [-1.0_f32, 1.0];
    for sx in signs {
        for sy in signs {
            append_arc_3d(
                center,
                rot,
                Vec3::new(sx * half.x, sy * half.y, -half.z),
                Vec3::X * sx,
                Vec3::Y * sy,
                falloff,
                segments,
                primitives,
            );
            append_arc_3d(
                center,
                rot,
                Vec3::new(sx * half.x, sy * half.y, half.z),
                Vec3::X * sx,
                Vec3::Y * sy,
                falloff,
                segments,
                primitives,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn append_arc_3d(
    center: Vec3,
    rot: Quat,
    corner: Vec3,
    u: Vec3,
    v: Vec3,
    radius: f32,
    segments: &mut Vec<(Vec3, Vec3)>,
    primitives: &mut Vec<GizmoPrimitive>,
) {
    let steps = 6;
    for i in 0..steps {
        let a0 = (i as f32 / steps as f32) * (TAU * 0.25);
        let a1 = ((i + 1) as f32 / steps as f32) * (TAU * 0.25);
        let p0 = center + rot * (corner + (u * a0.cos() + v * a0.sin()) * radius);
        let p1 = center + rot * (corner + (u * a1.cos() + v * a1.sin()) * radius);
        segments.push((p0, p1));
        push_line_3d(primitives, p0, p1, FALLOFF_COLOR, GizmoDepthMode::Overlay);
    }
}

fn append_zero_falloff_ticks_3d(center: Vec3, rot: Quat, half: Vec3, primitives: &mut Vec<GizmoPrimitive>) {
    let tick = (half.min_element() * 0.15).clamp(0.05, 0.2);
    for axis in [Vec3::X, -Vec3::X, Vec3::Y, -Vec3::Y, Vec3::Z, -Vec3::Z] {
        let surface = Vec3::new(axis.x * half.x, axis.y * half.y, axis.z * half.z);
        push_line_3d(
            primitives,
            center + rot * surface,
            center + rot * (surface + axis * tick),
            HARD_EDGE_COLOR,
            GizmoDepthMode::Overlay,
        );
    }
}

fn append_sphere_rings_3d(center: Vec3, rot: Quat, radius: f32, segments: &mut Vec<(Vec3, Vec3)>) {
    let steps = 24;
    for (u, v) in [(Vec3::X, Vec3::Y), (Vec3::X, Vec3::Z), (Vec3::Y, Vec3::Z)] {
        for i in 0..steps {
            let a0 = (i as f32 / steps as f32) * TAU;
            let a1 = ((i + 1) as f32 / steps as f32) * TAU;
            let p0 = center + rot * ((u * a0.cos() + v * a0.sin()) * radius);
            let p1 = center + rot * ((u * a1.cos() + v * a1.sin()) * radius);
            segments.push((p0, p1));
        }
    }
}

fn append_capsule_3d(
    center: Vec3,
    rot: Quat,
    radius: f32,
    half_height: f32,
    color: GizmoColor,
    segments: &mut Vec<(Vec3, Vec3)>,
    primitives: &mut Vec<GizmoPrimitive>,
) {
    let axis_y = rot * Vec3::Y;
    for sign in [-1.0_f32, 1.0] {
        let cap_center = center + axis_y * (half_height * sign);
        primitives.push(GizmoPrimitive::WireDisc {
            center: cap_center.to_array(),
            normal: axis_y.to_array(),
            radius,
            color,
            depth_mode: GizmoDepthMode::Overlay,
        });
        let steps = 12;
        for u in [Vec3::X, Vec3::Z] {
            for i in 0..steps {
                let a0 = (i as f32 / steps as f32) * (TAU * 0.5);
                let a1 = ((i + 1) as f32 / steps as f32) * (TAU * 0.5);
                let p0 = center
                    + rot * (Vec3::Y * (half_height * sign) + (u * a0.cos() + Vec3::Y * (a0.sin() * sign)) * radius);
                let p1 = center
                    + rot * (Vec3::Y * (half_height * sign) + (u * a1.cos() + Vec3::Y * (a1.sin() * sign)) * radius);
                segments.push((p0, p1));
                push_line_3d(primitives, p0, p1, color, GizmoDepthMode::Overlay);
            }
        }
    }
    for dir in [Vec3::X, -Vec3::X, Vec3::Z, -Vec3::Z] {
        let a = center + rot * (dir * radius - Vec3::Y * half_height);
        let b = center + rot * (dir * radius + Vec3::Y * half_height);
        segments.push((a, b));
        push_line_3d(primitives, a, b, color, GizmoDepthMode::Overlay);
    }
}

fn append_cylinder_3d(
    center: Vec3,
    rot: Quat,
    radius: f32,
    half_height: f32,
    color: GizmoColor,
    segments: &mut Vec<(Vec3, Vec3)>,
    primitives: &mut Vec<GizmoPrimitive>,
) {
    let axis_y = rot * Vec3::Y;
    for sign in [-1.0_f32, 1.0] {
        let cap_center = center + axis_y * (half_height * sign);
        primitives.push(GizmoPrimitive::WireDisc {
            center: cap_center.to_array(),
            normal: axis_y.to_array(),
            radius,
            color,
            depth_mode: GizmoDepthMode::Overlay,
        });
        let steps = 24;
        for i in 0..steps {
            let a0 = (i as f32 / steps as f32) * TAU;
            let a1 = ((i + 1) as f32 / steps as f32) * TAU;
            let p0 = center + rot * Vec3::new(a0.cos() * radius, half_height * sign, a0.sin() * radius);
            let p1 = center + rot * Vec3::new(a1.cos() * radius, half_height * sign, a1.sin() * radius);
            segments.push((p0, p1));
        }
    }
    for dir in [Vec3::X, -Vec3::X, Vec3::Z, -Vec3::Z] {
        let a = center + rot * (dir * radius - Vec3::Y * half_height);
        let b = center + rot * (dir * radius + Vec3::Y * half_height);
        segments.push((a, b));
        push_line_3d(primitives, a, b, color, GizmoDepthMode::Overlay);
    }
}

fn append_cylinder_falloff_3d(
    center: Vec3,
    rot: Quat,
    radius: f32,
    half_height: f32,
    falloff: f32,
    segments: &mut Vec<(Vec3, Vec3)>,
    primitives: &mut Vec<GizmoPrimitive>,
) {
    let axis_y = rot * Vec3::Y;
    for sign in [-1.0_f32, 1.0] {
        for (h_off, r_off) in [(half_height + falloff, radius), (half_height, radius + falloff)] {
            let cap_center = center + axis_y * (h_off * sign);
            primitives.push(GizmoPrimitive::WireDisc {
                center: cap_center.to_array(),
                normal: axis_y.to_array(),
                radius: r_off,
                color: FALLOFF_COLOR,
                depth_mode: GizmoDepthMode::Overlay,
            });
            let steps = 20;
            for i in 0..steps {
                let a0 = (i as f32 / steps as f32) * TAU;
                let a1 = ((i + 1) as f32 / steps as f32) * TAU;
                let p0 = center + rot * Vec3::new(a0.cos() * r_off, h_off * sign, a0.sin() * r_off);
                let p1 = center + rot * Vec3::new(a1.cos() * r_off, h_off * sign, a1.sin() * r_off);
                segments.push((p0, p1));
            }
        }
    }
    for dir in [Vec3::X, -Vec3::X, Vec3::Z, -Vec3::Z] {
        let a = center + rot * (dir * (radius + falloff) - Vec3::Y * half_height);
        let b = center + rot * (dir * (radius + falloff) + Vec3::Y * half_height);
        segments.push((a, b));
        push_line_3d(primitives, a, b, FALLOFF_COLOR, GizmoDepthMode::Overlay);
    }
}

fn append_hull_falloff_slices_3d(
    geometry: &ZoneGeometry3D,
    bounds_min: Vec3,
    bounds_max: Vec3,
    center: Vec3,
    falloff: f32,
    segments: &mut Vec<(Vec3, Vec3)>,
    primitives: &mut Vec<GizmoPrimitive>,
) {
    let pad = falloff + 0.15 * (bounds_max - bounds_min).length().max(1.0);
    let min = bounds_min - Vec3::splat(pad);
    let max = bounds_max + Vec3::splat(pad);

    let xy = marching_squares_2d(Vec2::new(min.x, min.y), Vec2::new(max.x, max.y), 36, 36, falloff, |p| {
        geometry.project(Vec3::new(p.x, p.y, center.z)).distance
    });
    for (a, b) in xy {
        let wa = Vec3::new(a.x, a.y, center.z);
        let wb = Vec3::new(b.x, b.y, center.z);
        segments.push((wa, wb));
        push_line_3d(primitives, wa, wb, FALLOFF_COLOR, GizmoDepthMode::Overlay);
    }

    let xz = marching_squares_2d(Vec2::new(min.x, min.z), Vec2::new(max.x, max.z), 36, 36, falloff, |p| {
        geometry.project(Vec3::new(p.x, center.y, p.y)).distance
    });
    for (a, b) in xz {
        let wa = Vec3::new(a.x, center.y, a.y);
        let wb = Vec3::new(b.x, center.y, b.y);
        segments.push((wa, wb));
        push_line_3d(primitives, wa, wb, FALLOFF_COLOR, GizmoDepthMode::Overlay);
    }

    let yz = marching_squares_2d(Vec2::new(min.y, min.z), Vec2::new(max.y, max.z), 36, 36, falloff, |p| {
        geometry.project(Vec3::new(center.x, p.x, p.y)).distance
    });
    for (a, b) in yz {
        let wa = Vec3::new(center.x, a.x, a.y);
        let wb = Vec3::new(center.x, b.x, b.y);
        segments.push((wa, wb));
        push_line_3d(primitives, wa, wb, FALLOFF_COLOR, GizmoDepthMode::Overlay);
    }
}
