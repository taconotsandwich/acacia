use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{Color, NodePose2D};
use glam::{EulerRot, Quat, Vec2, Vec3};

use super::helpers::point_segment_distance;
use super::{
    GizmoCameraView, HOT_WIDTH_GAIN_PX, THIN_LINE_WIDTH_PX, TransformGizmoPalette, TransformGizmoPart,
    TransformGizmoState,
};
use crate::gizmos2d::Gizmos2D;
use crate::gizmos3d::Gizmos3D;
use crate::style::GizmoMarkerShape;

/// World half-extents of a 3D Rect gizmo: explicit bounds when finite and
/// positive, otherwise a screen-constant fallback around `origin`.
pub(crate) fn rect_half_extents_3d(camera: &GizmoCameraView, origin: Vec3, rect_size: Option<Vec2>) -> Vec2 {
    if let Some(size) = rect_size
        && size.x.is_finite()
        && size.y.is_finite()
        && size.x > 1e-4
        && size.y > 1e-4
    {
        return size * 0.5;
    }
    Vec2::splat((camera.dp_scale_at(origin, 96.0) * 0.85).max(0.25))
}

/// World half-extents of a 2D Rect gizmo: explicit bounds when finite and
/// positive, otherwise a screen-constant fallback around `origin`.
pub(crate) fn rect_half_extents_2d(camera: &GizmoCameraView, origin: Vec3, rect_size: Option<Vec2>) -> Vec2 {
    if let Some(size) = rect_size
        && size.x.is_finite()
        && size.y.is_finite()
        && size.x > 1e-4
        && size.y > 1e-4
    {
        return size * 0.5;
    }
    Vec2::splat(camera.dp_scale_at(origin, 84.0) * 0.7)
}

/// The 4 rect corners in `(u, v)` order:
/// `0 = (-X, -Y)`, `1 = (+X, -Y)`, `2 = (+X, +Y)`, `3 = (-X, +Y)`.
pub(crate) fn rect_corners_3d(origin: Vec3, u: Vec3, v: Vec3, half: Vec2, offset: Vec2) -> [Vec3; 4] {
    let center = origin + u * offset.x + v * offset.y;
    let hx = u * half.x;
    let hy = v * half.y;
    [center - hx - hy, center + hx - hy, center + hx + hy, center - hx + hy]
}

fn rect_part_color(state: &TransformGizmoState, palette: &TransformGizmoPalette, part: TransformGizmoPart) -> Color {
    if state.active == part {
        palette.active
    } else if state.hovered == part {
        palette.hovered(palette.rect_border)
    } else {
        palette.rect_border
    }
}

fn rect_edge_width(state: &TransformGizmoState, edge: TransformGizmoPart) -> f32 {
    if state.active == edge || state.hovered == edge {
        THIN_LINE_WIDTH_PX + HOT_WIDTH_GAIN_PX
    } else {
        THIN_LINE_WIDTH_PX
    }
}

pub(crate) fn draw_rect_tool_3d(
    gizmos: &mut Gizmos3D,
    state: &TransformGizmoState,
    camera: &GizmoCameraView,
    palette: &TransformGizmoPalette,
) {
    let origin = state.pose.position;
    let u = (state.pose.rotation.to_glam() * Vec3::X).normalize();
    let v = (state.pose.rotation.to_glam() * Vec3::Y).normalize();
    let half = rect_half_extents_3d(camera, origin.to_glam(), state.rect_size);
    let corners = rect_corners_3d(origin.to_glam(), u, v, half, state.rect_offset);
    for idx in 0..4 {
        let part = TransformGizmoPart::RectEdge(idx as u8);
        let color = rect_part_color(state, palette, part);
        let mut scoped = gizmos.with_line_width(camera.px(rect_edge_width(state, part)));
        scoped.line(corners[idx].to_script(), corners[(idx + 1) % 4].to_script(), color);
    }
    for (idx, pt) in corners.into_iter().enumerate() {
        let part = TransformGizmoPart::RectCorner(idx as u8);
        let color = rect_part_color(state, palette, part);
        gizmos.marker(pt.to_script(), camera.px(8.0), GizmoMarkerShape::Square, color);
    }
}

pub(crate) fn draw_rect_tool_2d(
    gizmos: &mut Gizmos2D,
    state: &TransformGizmoState,
    size_2d: Vec2,
    camera: &GizmoCameraView,
    palette: &TransformGizmoPalette,
) {
    let origin = state.pose.position;
    let rot = state.pose.rotation.to_glam().to_euler(EulerRot::ZYX).0;
    let (s, c) = rot.sin_cos();
    let u = Vec3::new(c, s, 0.0);
    let v = Vec3::new(-s, c, 0.0);
    let explicit = state
        .rect_size
        .or_else(|| (size_2d.x > 1e-4 && size_2d.y > 1e-4).then_some(size_2d));
    let half = rect_half_extents_2d(camera, origin.to_glam(), explicit);
    let corners = rect_corners_3d(origin.to_glam(), u, v, half, state.rect_offset);
    for idx in 0..4 {
        let part = TransformGizmoPart::RectEdge(idx as u8);
        let color = rect_part_color(state, palette, part);
        let mut scoped = gizmos.with_line_width(camera.px(rect_edge_width(state, part)));
        scoped.line(
            corners[idx].truncate().to_script(),
            corners[(idx + 1) % 4].truncate().to_script(),
            color,
        );
    }
    for (idx, pt) in corners.into_iter().enumerate() {
        let part = TransformGizmoPart::RectCorner(idx as u8);
        let color = rect_part_color(state, palette, part);
        gizmos.marker(
            pt.truncate().to_script(),
            camera.px(7.0),
            GizmoMarkerShape::Square,
            color,
        );
    }
}

fn hit_test_rect_in_plane(
    origin: Vec3,
    u: Vec3,
    v: Vec3,
    half: Vec2,
    offset: Vec2,
    camera: &GizmoCameraView,
    cursor_px: Vec2,
) -> TransformGizmoPart {
    let corners = rect_corners_3d(origin, u, v, half, offset);
    let corner_threshold = camera.px(10.0);
    let mut best_corner: Option<(u8, f32)> = None;
    for (idx, pt) in corners.iter().enumerate() {
        if let Some(sp) = camera.world_to_screen(*pt) {
            let dist = cursor_px.distance(sp);
            if dist <= corner_threshold && best_corner.is_none_or(|(_, best)| dist < best) {
                best_corner = Some((idx as u8, dist));
            }
        }
    }
    if let Some((idx, _)) = best_corner {
        return TransformGizmoPart::RectCorner(idx);
    }

    let edge_threshold = camera.px(10.0);
    let mut best_edge: Option<(u8, f32)> = None;
    for idx in 0..4 {
        if let (Some(a), Some(b)) = (
            camera.world_to_screen(corners[idx]),
            camera.world_to_screen(corners[(idx + 1) % 4]),
        ) {
            let dist = point_segment_distance(cursor_px, a, b);
            if dist <= edge_threshold && best_edge.is_none_or(|(_, best)| dist < best) {
                best_edge = Some((idx as u8, dist));
            }
        }
    }
    if let Some((idx, _)) = best_edge {
        return TransformGizmoPart::RectEdge(idx);
    }

    let center = origin + u * offset.x + v * offset.y;
    if let Some(center_px) = camera.world_to_screen(center)
        && cursor_px.distance(center_px) <= camera.px(11.0)
    {
        return TransformGizmoPart::RectCenter;
    }

    let normal = u.cross(v).try_normalize().unwrap_or(Vec3::Z);
    if let Some(hit) = camera.project_onto_plane(cursor_px, origin, normal) {
        let rel = hit - center;
        if rel.dot(u).abs() <= half.x && rel.dot(v).abs() <= half.y {
            return TransformGizmoPart::RectCenter;
        }
    }

    TransformGizmoPart::None
}

pub(crate) fn hit_test_rect_3d(
    origin: Vec3,
    rotation: Quat,
    rect_size: Option<Vec2>,
    rect_offset: Vec2,
    camera: &GizmoCameraView,
    cursor_px: Vec2,
) -> TransformGizmoPart {
    let u = (rotation * Vec3::X).normalize();
    let v = (rotation * Vec3::Y).normalize();
    let half = rect_half_extents_3d(camera, origin, rect_size);
    hit_test_rect_in_plane(origin, u, v, half, rect_offset, camera, cursor_px)
}

pub(crate) fn hit_test_rect_2d(
    pose: NodePose2D,
    rect_size: Option<Vec2>,
    rect_offset: Vec2,
    camera: &GizmoCameraView,
    cursor_px: Vec2,
) -> TransformGizmoPart {
    let origin = pose.position.to_glam().extend(0.0);
    let (s, c) = pose.rotation.sin_cos();
    let u = Vec3::new(c, s, 0.0);
    let v = Vec3::new(-s, c, 0.0);
    let half = rect_half_extents_2d(camera, origin, rect_size);
    hit_test_rect_in_plane(origin, u, v, half, rect_offset, camera, cursor_px)
}
