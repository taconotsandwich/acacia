use acacia_core::engine::{ToGlam, ToScript};
use core::f32::consts::{FRAC_PI_2, TAU};

use acacia_core::{Color, Frustum, Plane, TextureRef};
use acacia_curve::engine::CubicSegment;
use glam::{Mat4, Quat, Vec2, Vec3};

use crate::stream::{
    GizmoIconDraw, GizmoMarker, GizmoPrimitiveBatch, GizmoSegment, GizmoTextLabel, GizmoTriangle, pack_style_flags,
};
use crate::style::{GizmoCap, GizmoMarkerShape, GizmoStyle};

/// Shared bundle passed into tessellation helpers to keep signatures concise.
pub(crate) struct TessellateTarget<'a> {
    pub(crate) batch: &'a mut GizmoPrimitiveBatch,
    pub(crate) style: GizmoStyle,
    pub(crate) matrix: Mat4,
    pub(crate) is_2d: bool,
}

impl TessellateTarget<'_> {
    fn rebind(&mut self, style: GizmoStyle, matrix: Mat4) -> TessellateTarget<'_> {
        TessellateTarget {
            batch: self.batch,
            style,
            matrix,
            is_2d: self.is_2d,
        }
    }
}

/// Record the shape `draw` makes into `batch`. A shape with a value that is not
/// finite is left out whole.
pub(crate) fn record(
    batch: &mut GizmoPrimitiveBatch,
    style: GizmoStyle,
    matrix: Mat4,
    is_2d: bool,
    draw: impl FnOnce(&mut TessellateTarget<'_>),
) {
    let start = batch.mark();
    draw(&mut TessellateTarget {
        batch,
        style,
        matrix,
        is_2d,
    });
    if !batch.is_finite_from(start) {
        batch.truncate(start);
    }
}

/// Compute an orthonormal basis `(tangent, bitangent, unit_normal)` from `normal`.
#[must_use]
pub(crate) fn basis_from_normal(normal: Vec3) -> (Vec3, Vec3, Vec3) {
    let n = normal.try_normalize().unwrap_or(Vec3::Y);
    let helper = if n.y.abs() < 0.99 { Vec3::Y } else { Vec3::X };
    let tangent = helper.cross(n).normalize();
    let bitangent = n.cross(tangent).normalize();
    (tangent, bitangent, n)
}

#[must_use]
pub(crate) fn circle_segments(radius: f32) -> usize {
    let approx = (radius.abs() * 24.0).round() as usize;
    approx.clamp(16, 64)
}

fn push_segment_raw(ctx: &mut TessellateTarget<'_>, a: Vec3, b: Vec3, arc_range: [f32; 2], rgba: [f32; 4], flags: u32) {
    ctx.batch.segments.push(GizmoSegment {
        a: [a.x, a.y, a.z, arc_range[0]],
        b: [b.x, b.y, b.z, arc_range[1]],
        color: rgba,
        width_px: ctx.style.line_width_px.max(0.25),
        dash_period_px: ctx.style.dash_period_px.max(1.0),
        style_flags: flags,
        layer_mask: ctx.style.layer_mask.value(),
    });
}

fn push_triangle_raw(ctx: &mut TessellateTarget<'_>, verts: [Vec3; 3], rgba: [f32; 4], flags: u32) {
    let [p0, p1, p2] = verts;
    ctx.batch.triangles.push(GizmoTriangle {
        p0: [p0.x, p0.y, p0.z, 1.0],
        p1: [p1.x, p1.y, p1.z, 1.0],
        p2: [p2.x, p2.y, p2.z, 1.0],
        color: rgba,
        style_flags: flags,
        layer_mask: ctx.style.layer_mask.value(),
        _pad0: 0,
        _pad1: 0,
    });
}

pub(crate) fn push_triangle(ctx: &mut TessellateTarget<'_>, a: Vec3, b: Vec3, c: Vec3, color: Color) {
    let rgba = ctx.style.resolve_color(color).to_linear().to_array();
    let flags = pack_style_flags(ctx.style, ctx.is_2d);
    let verts = [a, b, c].map(|v| ctx.matrix.transform_point3(v));
    push_triangle_raw(ctx, verts, rgba, flags);
}

pub(crate) fn push_marker(
    ctx: &mut TessellateTarget<'_>,
    pos: Vec3,
    size_px: f32,
    shape: GizmoMarkerShape,
    color: Color,
) {
    if size_px <= 0.0 {
        return;
    }
    let p = ctx.matrix.transform_point3(pos);
    let rgba = ctx.style.resolve_color(color).to_linear().to_array();
    ctx.batch.markers.push(GizmoMarker {
        pos_size: [p.x, p.y, p.z, size_px.max(1.0)],
        color: rgba,
        shape: shape as u32,
        style_flags: pack_style_flags(ctx.style, ctx.is_2d),
        layer_mask: ctx.style.layer_mask.value(),
        _pad: 0,
    });
}

pub(crate) fn push_polyline(ctx: &mut TessellateTarget<'_>, points: &[Vec3], closed: bool, color: Color) {
    if points.len() < 2 {
        return;
    }
    let rgba = ctx.style.resolve_color(color).to_linear().to_array();
    let flags = pack_style_flags(ctx.style, ctx.is_2d);
    let mut arc_len = 0.0_f32;
    let mut prev = ctx.matrix.transform_point3(points[0]);
    let first = prev;

    for &pt in &points[1..] {
        let cur = ctx.matrix.transform_point3(pt);
        let seg_len = prev.distance(cur);
        if seg_len > 1e-6 {
            let next_arc = arc_len + seg_len;
            push_segment_raw(ctx, prev, cur, [arc_len, next_arc], rgba, flags);
            arc_len = next_arc;
            prev = cur;
        }
    }
    if closed {
        let seg_len = prev.distance(first);
        if seg_len > 1e-6 {
            push_segment_raw(ctx, prev, first, [arc_len, arc_len + seg_len], rgba, flags);
        }
    } else if ctx.style.cap != GizmoCap::None {
        let tail_start = ctx.matrix.transform_point3(points[points.len() - 2]);
        push_cap(ctx, tail_start, prev, rgba, color);
    }
}

fn push_cap(ctx: &mut TessellateTarget<'_>, start: Vec3, end: Vec3, rgba: [f32; 4], raw_color: Color) {
    let diff = end - start;
    let len = diff.length();
    if len <= 1e-6 {
        return;
    }
    let dir = diff / len;
    let cap_size = (len * 0.15).clamp(0.05, 0.35);
    let cap_kind = ctx.style.cap;
    let cap_style = ctx.style.with_cap(GizmoCap::None);
    let is_2d = ctx.is_2d;
    let mut sub = ctx.rebind(cap_style, Mat4::IDENTITY);
    let flags = pack_style_flags(cap_style, is_2d);

    match cap_kind {
        GizmoCap::None => {}
        GizmoCap::Dot => {
            let px = (cap_style.line_width_px * 2.8).max(5.0);
            push_marker(&mut sub, end, px, GizmoMarkerShape::Dot, raw_color);
        }
        GizmoCap::Arrow => {
            if is_2d {
                let side = Vec3::new(-dir.y, dir.x, 0.0);
                let base = end - dir * cap_size;
                let w = cap_size * 0.45;
                push_segment_raw(&mut sub, end, base + side * w, [0.0, cap_size], rgba, flags);
                push_segment_raw(&mut sub, end, base - side * w, [0.0, cap_size], rgba, flags);
            } else {
                let (u, v, _) = basis_from_normal(dir);
                let base = end - dir * cap_size;
                let w = cap_size * 0.4;
                for offset in [u * w, -u * w, v * w, -v * w] {
                    push_segment_raw(&mut sub, end, base + offset, [0.0, cap_size], rgba, flags);
                }
            }
        }
        GizmoCap::Tick => {
            let perp = if is_2d {
                Vec3::new(-dir.y, dir.x, 0.0)
            } else {
                basis_from_normal(dir).0
            };
            let half = cap_size * 0.5;
            push_segment_raw(
                &mut sub,
                end - perp * half,
                end + perp * half,
                [0.0, cap_size],
                rgba,
                flags,
            );
        }
        GizmoCap::Diamond => {
            let (u, v, _) = if is_2d {
                (Vec3::new(-dir.y, dir.x, 0.0), Vec3::Z, dir)
            } else {
                basis_from_normal(dir)
            };
            let r = cap_size * 0.45;
            let pts = [end + dir * r, end + u * r, end - dir * r, end - u * r];
            push_polyline(&mut sub, &pts, true, raw_color);
            if !is_2d {
                let pts_v = [end + dir * r, end + v * r, end - dir * r, end - v * r];
                push_polyline(&mut sub, &pts_v, true, raw_color);
            }
        }
    }
}

pub(crate) fn push_triangle_fan(
    ctx: &mut TessellateTarget<'_>,
    center: Vec3,
    rim: &[Vec3],
    closed: bool,
    color: Color,
) {
    if rim.len() < 2 {
        return;
    }
    let rgba = ctx.style.resolve_color(color).to_linear().to_array();
    let flags = pack_style_flags(ctx.style, ctx.is_2d);
    let c = ctx.matrix.transform_point3(center);
    let count = if closed { rim.len() } else { rim.len() - 1 };
    for i in 0..count {
        let p1 = ctx.matrix.transform_point3(rim[i]);
        let p2 = ctx.matrix.transform_point3(rim[(i + 1) % rim.len()]);
        push_triangle_raw(ctx, [c, p1, p2], rgba, flags);
    }
}

pub(crate) fn push_arc_3d(
    ctx: &mut TessellateTarget<'_>,
    center: Vec3,
    normal: Vec3,
    start_dir: Vec3,
    radius: f32,
    angles: [f32; 2],
    filled_and_color: (bool, Color),
) {
    let [_, sweep_rad] = angles;
    let (filled, color) = filled_and_color;
    if radius <= 1e-6 || sweep_rad.abs() <= 1e-6 {
        return;
    }
    let n = normal.try_normalize().unwrap_or(Vec3::Z);
    let ortho = start_dir - n * start_dir.dot(n);
    let u = ortho.try_normalize().unwrap_or_else(|| basis_from_normal(n).0);
    let v = n.cross(u).normalize();

    let steps = ((sweep_rad.abs() / TAU) * circle_segments(radius) as f32)
        .ceil()
        .clamp(4.0, 64.0) as usize;
    let closed = (sweep_rad.abs() - TAU).abs() < 1e-3;
    let pt_count = if closed { steps } else { steps + 1 };
    let mut pts = Vec::with_capacity(pt_count);
    for i in 0..pt_count {
        let theta = sweep_rad * (i as f32 / steps as f32);
        pts.push(center + (u * theta.cos() + v * theta.sin()) * radius);
    }
    if filled {
        push_triangle_fan(ctx, center, &pts, closed, color);
    } else {
        push_polyline(ctx, &pts, closed, color);
    }
}

pub(crate) fn push_annulus_2d(
    ctx: &mut TessellateTarget<'_>,
    center: Vec2,
    radii: [f32; 2],
    angles: [f32; 2],
    color: Color,
) {
    if radii[0] < 0.0 || radii[1] < 0.0 {
        return;
    }
    let r_in = radii[0];
    let r_out = radii[1].max(r_in);
    let [start_rad, sweep_rad] = angles;
    if r_out <= 1e-6 || sweep_rad.abs() <= 1e-6 {
        return;
    }
    let steps = ((sweep_rad.abs() / TAU) * circle_segments(r_out) as f32)
        .ceil()
        .clamp(6.0, 64.0) as usize;
    let rgba = ctx.style.resolve_color(color).to_linear().to_array();
    let flags = pack_style_flags(ctx.style, true);

    for i in 0..steps {
        let a0 = start_rad + sweep_rad * (i as f32 / steps as f32);
        let a1 = start_rad + sweep_rad * ((i + 1) as f32 / steps as f32);
        let (s0, c0) = a0.sin_cos();
        let (s1, c1) = a1.sin_cos();
        let i0 = ctx
            .matrix
            .transform_point3(Vec3::new(center.x + c0 * r_in, center.y + s0 * r_in, 0.0));
        let o0 = ctx
            .matrix
            .transform_point3(Vec3::new(center.x + c0 * r_out, center.y + s0 * r_out, 0.0));
        let i1 = ctx
            .matrix
            .transform_point3(Vec3::new(center.x + c1 * r_in, center.y + s1 * r_in, 0.0));
        let o1 = ctx
            .matrix
            .transform_point3(Vec3::new(center.x + c1 * r_out, center.y + s1 * r_out, 0.0));
        push_triangle_raw(ctx, [i0, o0, o1], rgba, flags);
        push_triangle_raw(ctx, [i0, o1, i1], rgba, flags);
    }
}

pub(crate) fn push_rect_2d(
    ctx: &mut TessellateTarget<'_>,
    center: Vec2,
    size: Vec2,
    angle_rad: f32,
    filled: bool,
    color: Color,
) {
    if size.min_element() < 0.0 {
        return;
    }
    let half = size * 0.5;
    let rot = Mat4::from_translation(Vec3::new(center.x, center.y, 0.0)) * Mat4::from_rotation_z(angle_rad);
    let m = ctx.matrix * rot;
    let corners = [
        Vec3::new(-half.x, -half.y, 0.0),
        Vec3::new(half.x, -half.y, 0.0),
        Vec3::new(half.x, half.y, 0.0),
        Vec3::new(-half.x, half.y, 0.0),
    ];
    let mut sub = ctx.rebind(ctx.style, m);
    if filled {
        let rgba = sub.style.resolve_color(color).to_linear().to_array();
        let flags = pack_style_flags(sub.style, true);
        let p: [Vec3; 4] = corners.map(|c| sub.matrix.transform_point3(c));
        push_triangle_raw(&mut sub, [p[0], p[1], p[2]], rgba, flags);
        push_triangle_raw(&mut sub, [p[0], p[2], p[3]], rgba, flags);
    } else {
        push_polyline(&mut sub, &corners, true, color);
    }
}

pub(crate) fn push_capsule_2d(
    ctx: &mut TessellateTarget<'_>,
    center: Vec2,
    radius: f32,
    half_height: f32,
    angle_rad: f32,
    color: Color,
) {
    if radius < 0.0 || half_height < 0.0 {
        return;
    }
    let r = radius;
    let h = half_height;
    let m = ctx.matrix * Mat4::from_translation(center.extend(0.0)) * Mat4::from_rotation_z(angle_rad);
    let mut sub = ctx.rebind(ctx.style, m);
    if h <= 1e-6 {
        push_arc_3d(&mut sub, Vec3::ZERO, Vec3::Z, Vec3::X, r, [0.0, TAU], (false, color));
        return;
    }
    let pi = core::f32::consts::PI;
    push_arc_3d(
        &mut sub,
        Vec3::new(0.0, h, 0.0),
        Vec3::Z,
        Vec3::X,
        r,
        [0.0, pi],
        (false, color),
    );
    push_arc_3d(
        &mut sub,
        Vec3::new(0.0, -h, 0.0),
        Vec3::Z,
        -Vec3::X,
        r,
        [0.0, pi],
        (false, color),
    );
    push_polyline(&mut sub, &[Vec3::new(-r, -h, 0.0), Vec3::new(-r, h, 0.0)], false, color);
    push_polyline(&mut sub, &[Vec3::new(r, -h, 0.0), Vec3::new(r, h, 0.0)], false, color);
}

pub(crate) fn push_box_3d(
    ctx: &mut TessellateTarget<'_>,
    center: Vec3,
    rot: Quat,
    size: Vec3,
    filled: bool,
    color: Color,
) {
    if size.min_element() < 0.0 {
        return;
    }
    let m = ctx.matrix * Mat4::from_scale_rotation_translation(size, rot, center);
    let v = [
        Vec3::new(-0.5, -0.5, -0.5),
        Vec3::new(0.5, -0.5, -0.5),
        Vec3::new(0.5, 0.5, -0.5),
        Vec3::new(-0.5, 0.5, -0.5),
        Vec3::new(-0.5, -0.5, 0.5),
        Vec3::new(0.5, -0.5, 0.5),
        Vec3::new(0.5, 0.5, 0.5),
        Vec3::new(-0.5, 0.5, 0.5),
    ];
    if filled {
        let faces = [
            [0, 1, 2, 3],
            [5, 4, 7, 6],
            [4, 0, 3, 7],
            [1, 5, 6, 2],
            [3, 2, 6, 7],
            [4, 5, 1, 0],
        ];
        let mut sub = ctx.rebind(ctx.style, m);
        let rgba = sub.style.resolve_color(color).to_linear().to_array();
        let flags = pack_style_flags(sub.style, false);
        let p: [Vec3; 8] = v.map(|c| sub.matrix.transform_point3(c));
        for f in faces {
            push_triangle_raw(&mut sub, [p[f[0]], p[f[1]], p[f[2]]], rgba, flags);
            push_triangle_raw(&mut sub, [p[f[0]], p[f[2]], p[f[3]]], rgba, flags);
        }
    } else {
        let edges = [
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
        ];
        let mut sub = ctx.rebind(ctx.style.with_cap(GizmoCap::None), m);
        for (a, b) in edges {
            push_polyline(&mut sub, &[v[a], v[b]], false, color);
        }
    }
}

pub(crate) fn push_sphere_3d(ctx: &mut TessellateTarget<'_>, center: Vec3, radius: f32, filled: bool, color: Color) {
    if radius <= 1e-6 {
        return;
    }
    if !filled {
        push_arc_3d(ctx, center, Vec3::X, Vec3::Y, radius, [0.0, TAU], (false, color));
        push_arc_3d(ctx, center, Vec3::Y, Vec3::X, radius, [0.0, TAU], (false, color));
        push_arc_3d(ctx, center, Vec3::Z, Vec3::X, radius, [0.0, TAU], (false, color));
        return;
    }
    let stacks = 10_usize;
    let slices = 16_usize;
    let rgba = ctx.style.resolve_color(color).to_linear().to_array();
    let flags = pack_style_flags(ctx.style, false);
    for i in 0..stacks {
        let phi0 = core::f32::consts::PI * (i as f32 / stacks as f32) - FRAC_PI_2;
        let phi1 = core::f32::consts::PI * ((i + 1) as f32 / stacks as f32) - FRAC_PI_2;
        for j in 0..slices {
            let th0 = TAU * (j as f32 / slices as f32);
            let th1 = TAU * ((j + 1) as f32 / slices as f32);
            let p00 = sphere_pt(ctx.matrix, center, radius, phi0, th0);
            let p10 = sphere_pt(ctx.matrix, center, radius, phi1, th0);
            let p11 = sphere_pt(ctx.matrix, center, radius, phi1, th1);
            let p01 = sphere_pt(ctx.matrix, center, radius, phi0, th1);
            push_triangle_raw(ctx, [p00, p10, p11], rgba, flags);
            push_triangle_raw(ctx, [p00, p11, p01], rgba, flags);
        }
    }
}

fn sphere_pt(matrix: Mat4, center: Vec3, r: f32, phi: f32, theta: f32) -> Vec3 {
    let (sp, cp) = phi.sin_cos();
    let (st, ct) = theta.sin_cos();
    matrix.transform_point3(center + Vec3::new(cp * ct * r, sp * r, cp * st * r))
}

pub(crate) fn push_capsule_3d(
    ctx: &mut TessellateTarget<'_>,
    center: Vec3,
    rot: Quat,
    radius: f32,
    half_height: f32,
    color: Color,
) {
    if radius < 0.0 || half_height < 0.0 {
        return;
    }
    let r = radius;
    let h = half_height;
    let m = ctx.matrix * Mat4::from_rotation_translation(rot, center);
    let mut sub = ctx.rebind(ctx.style, m);
    if h <= 1e-6 {
        push_sphere_3d(&mut sub, Vec3::ZERO, r, false, color);
        return;
    }
    push_arc_3d(
        &mut sub,
        Vec3::new(0.0, h, 0.0),
        Vec3::Y,
        Vec3::X,
        r,
        [0.0, TAU],
        (false, color),
    );
    push_arc_3d(
        &mut sub,
        Vec3::new(0.0, -h, 0.0),
        Vec3::Y,
        Vec3::X,
        r,
        [0.0, TAU],
        (false, color),
    );
    let pi = core::f32::consts::PI;
    push_arc_3d(
        &mut sub,
        Vec3::new(0.0, h, 0.0),
        Vec3::Z,
        Vec3::X,
        r,
        [0.0, pi],
        (false, color),
    );
    push_arc_3d(
        &mut sub,
        Vec3::new(0.0, h, 0.0),
        Vec3::X,
        -Vec3::Z,
        r,
        [0.0, pi],
        (false, color),
    );
    push_arc_3d(
        &mut sub,
        Vec3::new(0.0, -h, 0.0),
        Vec3::Z,
        -Vec3::X,
        r,
        [0.0, pi],
        (false, color),
    );
    push_arc_3d(
        &mut sub,
        Vec3::new(0.0, -h, 0.0),
        Vec3::X,
        Vec3::Z,
        r,
        [0.0, pi],
        (false, color),
    );
    for side in [Vec3::X, -Vec3::X, Vec3::Z, -Vec3::Z] {
        let p = side * r;
        push_polyline(&mut sub, &[p - Vec3::Y * h, p + Vec3::Y * h], false, color);
    }
}

pub(crate) fn push_cylinder_3d(
    ctx: &mut TessellateTarget<'_>,
    center: Vec3,
    rot: Quat,
    radius: f32,
    half_height: f32,
    color: Color,
) {
    if radius < 0.0 || half_height < 0.0 {
        return;
    }
    let r = radius;
    let h = half_height;
    let m = ctx.matrix * Mat4::from_rotation_translation(rot, center);
    let mut sub = ctx.rebind(ctx.style, m);
    push_arc_3d(
        &mut sub,
        Vec3::new(0.0, h, 0.0),
        Vec3::Y,
        Vec3::X,
        r,
        [0.0, TAU],
        (false, color),
    );
    push_arc_3d(
        &mut sub,
        Vec3::new(0.0, -h, 0.0),
        Vec3::Y,
        Vec3::X,
        r,
        [0.0, TAU],
        (false, color),
    );
    for side in [Vec3::X, -Vec3::X, Vec3::Z, -Vec3::Z] {
        let p = side * r;
        push_polyline(&mut sub, &[p - Vec3::Y * h, p + Vec3::Y * h], false, color);
    }
}

pub(crate) fn push_cone_3d(
    ctx: &mut TessellateTarget<'_>,
    apex: Vec3,
    dir: Vec3,
    length: f32,
    angle_rad: f32,
    color: Color,
) {
    if length <= 1e-6 || angle_rad <= 1e-6 {
        return;
    }
    let (u, v, axis) = basis_from_normal(dir);
    let half_angle = (angle_rad * 0.5).min(FRAC_PI_2 - 0.02);
    let base_center = apex + axis * length;
    let base_radius = length * half_angle.tan();
    push_arc_3d(ctx, base_center, axis, u, base_radius, [0.0, TAU], (false, color));
    for rim_dir in [u, -u, v, -v] {
        push_polyline(ctx, &[apex, base_center + rim_dir * base_radius], false, color);
    }
}

/// The point on all three planes. Each plane holds `normal.dot(x) = -d`, so
/// Cramer's rule gives `x = -(d0 (n1 x n2) + d1 (n2 x n0) + d2 (n0 x n1)) / (n0 . (n1 x n2))`.
fn intersect_3_planes(p0: Plane, p1: Plane, p2: Plane) -> Option<Vec3> {
    let n1xn2 = p1.normal.cross(p2.normal);
    let denom = p0.normal.dot(n1xn2);
    if denom.abs() < 1e-6 {
        return None;
    }
    let numer = n1xn2 * p0.d + p2.normal.cross(p0.normal) * p1.d + p0.normal.cross(p1.normal) * p2.d;
    Some((-numer / denom).to_glam())
}

pub(crate) fn push_frustum_3d(ctx: &mut TessellateTarget<'_>, frustum: &Frustum, color: Color) {
    let p = acacia_core::engine::frustum_planes(frustum);
    let corner_indices = [
        (0, 2, 4),
        (1, 2, 4),
        (1, 3, 4),
        (0, 3, 4),
        (0, 2, 5),
        (1, 2, 5),
        (1, 3, 5),
        (0, 3, 5),
    ];
    let mut corners = [Vec3::ZERO; 8];
    for (idx, &(a, b, c)) in corner_indices.iter().enumerate() {
        let Some(pt) = intersect_3_planes(p[a], p[b], p[c]) else {
            return;
        };
        corners[idx] = pt;
    }
    let edges = [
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
    ];
    let mut sub = ctx.rebind(ctx.style.with_cap(GizmoCap::None), ctx.matrix);
    for (a, b) in edges {
        push_polyline(&mut sub, &[corners[a], corners[b]], false, color);
    }
}

pub(crate) fn push_bezier(ctx: &mut TessellateTarget<'_>, control_pts: [Vec3; 4], segments: u32, color: Color) {
    let curve = CubicSegment::new(control_pts.to_script());
    let steps = segments.clamp(2, 128) as usize;
    let pts: Vec<Vec3> = (0..=steps)
        .map(|i| curve.value(i as f32 / steps as f32).to_glam())
        .collect();
    push_polyline(ctx, &pts, false, color);
}

pub(crate) fn push_grid(
    ctx: &mut TessellateTarget<'_>,
    origin: Vec3,
    axes: [Vec3; 2],
    cell_size: Vec2,
    cells: [u32; 2],
    color: Color,
) {
    if cell_size.min_element() < 0.0 {
        return;
    }
    let [u_axis, v_axis] = axes;
    let nx = cells[0].clamp(1, 256) as i32;
    let ny = cells[1].clamp(1, 256) as i32;
    let half_w = nx as f32 * cell_size.x * 0.5;
    let half_h = ny as f32 * cell_size.y * 0.5;
    let mut sub = ctx.rebind(ctx.style.with_cap(GizmoCap::None), ctx.matrix);

    for ix in 0..=nx {
        let x = -half_w + ix as f32 * cell_size.x;
        let a = origin + u_axis * x - v_axis * half_h;
        let b = origin + u_axis * x + v_axis * half_h;
        push_polyline(&mut sub, &[a, b], false, color);
    }
    for iy in 0..=ny {
        let y = -half_h + iy as f32 * cell_size.y;
        let a = origin - u_axis * half_w + v_axis * y;
        let b = origin + u_axis * half_w + v_axis * y;
        push_polyline(&mut sub, &[a, b], false, color);
    }
}

pub(crate) fn push_arrow(ctx: &mut TessellateTarget<'_>, start: Vec3, end: Vec3, head_size: f32, color: Color) {
    if head_size < 0.0 {
        return;
    }
    let dir = (end - start).try_normalize();
    let is_2d = ctx.is_2d;
    let mut sub = ctx.rebind(ctx.style.with_cap(GizmoCap::None), ctx.matrix);
    push_polyline(&mut sub, &[start, end], false, color);
    let Some(dir) = dir else {
        return;
    };
    let head = head_size.max(0.01);
    let base = end - dir * head;
    if is_2d {
        let side = Vec3::new(-dir.y, dir.x, 0.0) * (head * 0.45);
        push_polyline(&mut sub, &[base + side, end, base - side], false, color);
    } else {
        let (u, v, _) = basis_from_normal(dir);
        let w = head * 0.4;
        for offset in [u * w, -u * w, v * w, -v * w] {
            push_polyline(&mut sub, &[end, base + offset], false, color);
        }
    }
}

pub(crate) fn push_icon(
    ctx: &mut TessellateTarget<'_>,
    position: Vec3,
    texture: TextureRef,
    size_px: f32,
    tint: Color,
) {
    if texture.is_nil() || size_px <= 0.0 {
        return;
    }
    ctx.batch.icons.push(GizmoIconDraw {
        position: ctx.matrix.transform_point3(position),
        texture,
        size_px: size_px.max(1.0),
        color: ctx.style.resolve_color(tint),
        depth_mode: ctx.style.depth_mode,
        layer_mask: ctx.style.layer_mask.value(),
        is_2d: ctx.is_2d,
    });
}

pub(crate) fn push_label(
    ctx: &mut TessellateTarget<'_>,
    position: Vec3,
    text: String,
    color: Color,
    font_size_px: f32,
) {
    if font_size_px <= 0.0 {
        return;
    }
    ctx.batch.labels.push(GizmoTextLabel {
        position: ctx.matrix.transform_point3(position),
        text,
        color: ctx.style.resolve_color(color),
        font_size_px: font_size_px.max(6.0),
        depth_mode: ctx.style.depth_mode,
        layer_mask: ctx.style.layer_mask.value(),
        is_2d: ctx.is_2d,
    });
}

pub(crate) fn push_mesh_3d(
    ctx: &mut TessellateTarget<'_>,
    vertices: &[Vec3],
    indices: &[u32],
    filled: bool,
    color: Color,
) {
    let chunks = indices.as_chunks::<3>().0;
    if filled {
        let rgba = ctx.style.resolve_color(color).to_linear().to_array();
        let flags = pack_style_flags(ctx.style, false);
        for &[i0, i1, i2] in chunks {
            let (Some(&v0), Some(&v1), Some(&v2)) = (
                vertices.get(i0 as usize),
                vertices.get(i1 as usize),
                vertices.get(i2 as usize),
            ) else {
                continue;
            };
            push_triangle_raw(
                ctx,
                [
                    ctx.matrix.transform_point3(v0),
                    ctx.matrix.transform_point3(v1),
                    ctx.matrix.transform_point3(v2),
                ],
                rgba,
                flags,
            );
        }
    } else {
        let mut sub = ctx.rebind(ctx.style.with_cap(GizmoCap::None), ctx.matrix);
        for &[i0, i1, i2] in chunks {
            let (Some(&v0), Some(&v1), Some(&v2)) = (
                vertices.get(i0 as usize),
                vertices.get(i1 as usize),
                vertices.get(i2 as usize),
            ) else {
                continue;
            };
            push_polyline(&mut sub, &[v0, v1, v2], true, color);
        }
    }
}
