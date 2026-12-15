use acacia_core::{Aabb3D, AssetId, Color, Frustum, NodePose3D, Plane};
use acacia_ecs::Resource;
use glam::{Mat4, Quat, Vec2, Vec3};

use crate::asset::GizmoAsset3D;
use crate::config::GizmoConfigStore;
use crate::recorder::{
    GizmoRecorder, define_gizmo_scope, style_with_cap, style_with_color, style_with_dash_period, style_with_depth_mode,
    style_with_duration, style_with_group, style_with_join, style_with_line_style, style_with_line_width,
};
use crate::stream::{GizmoBatchTransform, GizmoPrimitiveBatch};
use crate::style::{
    GizmoCap, GizmoDepthMode, GizmoGroup, GizmoLineJoin, GizmoLineStyle, GizmoMarkerShape, GizmoStyle,
};
use crate::tessellate::{self, TessellateTarget};

define_gizmo_scope!(
    GizmoScope3D,
    Gizmos3D,
    GizmoScopeTarget3D,
    "RAII scope guard restoring [`GizmoStyle`] or matrix state on a 3D gizmo target when dropped."
);

/// World resource for immediate and timed 3D debug/editor gizmo drawing.
#[derive(Clone, Debug)]
pub struct Gizmos3D {
    pub(crate) recorder: GizmoRecorder,
}

impl Default for Gizmos3D {
    fn default() -> Self {
        Self::new()
    }
}

impl Gizmos3D {
    /// Create an empty 3D gizmo collector.
    #[must_use]
    pub fn new() -> Self {
        Self {
            recorder: GizmoRecorder::new(false),
        }
    }

    /// Enable or disable recording into `Gizmos3D`.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.recorder.enabled = enabled;
    }

    /// Returns `true` when `Gizmos3D` is recording draws.
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.recorder.enabled
    }

    /// Push `style` onto the stack and restore the previous style when the guard drops.
    pub fn with_style(&mut self, style: GizmoStyle) -> GizmoScope3D<'_, Self> {
        GizmoScope3D::style(self, style)
    }

    /// Push a style override with `color` tint (`Color::WHITE` leaves explicit colors unchanged).
    pub fn with_color(&mut self, color: Color) -> GizmoScope3D<'_, Self> {
        let style = style_with_color(self.recorder.current_style(), color);
        GizmoScope3D::style(self, style)
    }

    /// Push a style override with stroke width in logical pixels.
    pub fn with_line_width(&mut self, line_width_px: f32) -> GizmoScope3D<'_, Self> {
        let style = style_with_line_width(self.recorder.current_style(), line_width_px);
        GizmoScope3D::style(self, style)
    }

    /// Push a depth testing override.
    pub fn with_depth_mode(&mut self, depth_mode: GizmoDepthMode) -> GizmoScope3D<'_, Self> {
        let style = style_with_depth_mode(self.recorder.current_style(), depth_mode);
        GizmoScope3D::style(self, style)
    }

    /// Push a line dash pattern override.
    pub fn with_line_style(&mut self, line_style: GizmoLineStyle) -> GizmoScope3D<'_, Self> {
        let style = style_with_line_style(self.recorder.current_style(), line_style);
        GizmoScope3D::style(self, style)
    }

    /// Push a polyline corner join override.
    pub fn with_join(&mut self, join: GizmoLineJoin) -> GizmoScope3D<'_, Self> {
        let style = style_with_join(self.recorder.current_style(), join);
        GizmoScope3D::style(self, style)
    }

    /// Push an endpoint cap override.
    pub fn with_cap(&mut self, cap: GizmoCap) -> GizmoScope3D<'_, Self> {
        let style = style_with_cap(self.recorder.current_style(), cap);
        GizmoScope3D::style(self, style)
    }

    /// Push a dash cycle period override in logical pixels.
    pub fn with_dash_period(&mut self, dash_period_px: f32) -> GizmoScope3D<'_, Self> {
        let style = style_with_dash_period(self.recorder.current_style(), dash_period_px);
        GizmoScope3D::style(self, style)
    }

    /// Push a retention duration in seconds (`0` = current frame only).
    pub fn with_duration(&mut self, duration_secs: f32) -> GizmoScope3D<'_, Self> {
        let style = style_with_duration(self.recorder.current_style(), duration_secs);
        GizmoScope3D::style(self, style)
    }

    /// Push a logical visibility group override.
    pub fn with_group(&mut self, group: GizmoGroup) -> GizmoScope3D<'_, Self> {
        let style = style_with_group(self.recorder.current_style(), group);
        GizmoScope3D::style(self, style)
    }

    /// Push a camera culling layer mask override.
    pub fn with_layer_mask(&mut self, layer_mask: u32) -> GizmoScope3D<'_, Self> {
        let style = self.recorder.current_style().with_layer_mask(layer_mask);
        GizmoScope3D::style(self, style)
    }

    /// Push `pose` onto the transform stack and restore it when the guard drops.
    pub fn with_pose(&mut self, pose: NodePose3D) -> GizmoScope3D<'_, Self> {
        GizmoScope3D::matrix(self, pose.to_mat4())
    }

    /// Push a 4x4 transform matrix onto the transform stack.
    pub fn with_matrix(&mut self, matrix: Mat4) -> GizmoScope3D<'_, Self> {
        GizmoScope3D::matrix(self, matrix)
    }

    /// Push an explicit style without a scope guard. Pair with [`Self::pop_style`].
    pub fn push_style(&mut self, style: GizmoStyle) {
        self.recorder.push_style(style);
    }

    /// Pop the top style override, returning `false` if only the base default remains.
    pub fn pop_style(&mut self) -> bool {
        self.recorder.pop_style()
    }

    /// Push an explicit 4x4 matrix without a scope guard. Pair with [`Self::pop_matrix`].
    pub fn push_matrix(&mut self, matrix: Mat4) {
        self.recorder.push_matrix(matrix);
    }

    /// Pop the top transform matrix, returning `false` if only identity remains.
    pub fn pop_matrix(&mut self) -> bool {
        self.recorder.pop_matrix()
    }

    fn emit_target<F>(&mut self, draw: F)
    where
        F: FnOnce(&mut TessellateTarget<'_>),
    {
        self.recorder.emit(|batch, style, matrix, is_2d| {
            let mut ctx = TessellateTarget {
                batch,
                style,
                matrix,
                is_2d,
            };
            draw(&mut ctx);
        });
    }

    /// Draw a filled 3D triangle with vertices `a`, `b`, `c`.
    pub fn triangle(&mut self, a: Vec3, b: Vec3, c: Vec3, color: Color) {
        self.emit_target(|ctx| tessellate::push_triangle(ctx, a, b, c, color));
    }

    /// Draw a 3D line segment between `a` and `b`.
    pub fn line(&mut self, a: Vec3, b: Vec3, color: Color) {
        self.emit_target(|ctx| draw_3d_primitive::polyline(ctx, &[a, b], false, color));
    }

    /// Draw a 3D ray from `origin` along `dir`.
    pub fn ray(&mut self, origin: Vec3, dir: Vec3, color: Color) {
        self.emit_target(|ctx| draw_3d_primitive::polyline(ctx, &[origin, origin + dir], false, color));
    }

    /// Draw a 3D open or closed polyline through `points`.
    pub fn polyline(&mut self, points: &[Vec3], closed: bool, color: Color) {
        self.emit_target(|ctx| draw_3d_primitive::polyline(ctx, points, closed, color));
    }

    /// Draw a 3D wireframe circle in the plane perpendicular to `normal`.
    pub fn circle(&mut self, center: Vec3, normal: Vec3, radius: f32, color: Color) {
        self.emit_target(|ctx| draw_3d_primitive::circle(ctx, center, normal, radius, false, color));
    }

    /// Draw a 3D filled disc in the plane perpendicular to `normal`.
    pub fn circle_filled(&mut self, center: Vec3, normal: Vec3, radius: f32, color: Color) {
        self.emit_target(|ctx| draw_3d_primitive::circle(ctx, center, normal, radius, true, color));
    }

    /// Draw a 3D circular arc around `center` starting along `start_dir` spanning `sweep_rad`.
    pub fn arc(&mut self, center: Vec3, normal: Vec3, start_dir: Vec3, radius: f32, sweep_rad: f32, color: Color) {
        self.emit_target(|ctx| {
            tessellate::push_arc_3d(ctx, center, normal, start_dir, radius, [0.0, sweep_rad], (false, color));
        });
    }

    /// Draw a filled 3D circular pie sector around `center` starting along `start_dir` spanning `sweep_rad`.
    pub fn sector(&mut self, center: Vec3, normal: Vec3, start_dir: Vec3, radius: f32, sweep_rad: f32, color: Color) {
        self.emit_target(|ctx| {
            tessellate::push_arc_3d(ctx, center, normal, start_dir, radius, [0.0, sweep_rad], (true, color));
        });
    }

    /// Draw an oriented wireframe 3D box at `pose` with full `size`.
    pub fn wire_box(&mut self, pose: NodePose3D, size: Vec3, color: Color) {
        self.emit_target(|ctx| {
            tessellate::push_box_3d(ctx, pose.position, pose.rotation, size * pose.scale, false, color);
        });
    }

    /// Draw an oriented filled 3D box at `pose` with full `size`.
    pub fn box_filled(&mut self, pose: NodePose3D, size: Vec3, color: Color) {
        self.emit_target(|ctx| {
            tessellate::push_box_3d(ctx, pose.position, pose.rotation, size * pose.scale, true, color);
        });
    }

    /// Draw an axis-aligned 3D bounding box.
    pub fn aabb(&mut self, bounds: Aabb3D, color: Color) {
        if bounds.is_empty() {
            return;
        }
        self.wire_box(
            NodePose3D::new(bounds.center(), Quat::IDENTITY, Vec3::ONE),
            bounds.size(),
            color,
        );
    }

    /// Draw a 3D wireframe sphere.
    pub fn wire_sphere(&mut self, center: Vec3, radius: f32, color: Color) {
        self.emit_target(|ctx| tessellate::push_sphere_3d(ctx, center, radius, false, color));
    }

    /// Draw a 3D filled sphere.
    pub fn sphere_filled(&mut self, center: Vec3, radius: f32, color: Color) {
        self.emit_target(|ctx| tessellate::push_sphere_3d(ctx, center, radius, true, color));
    }

    /// Draw a wireframe 3D capsule aligned with `pose`'s local Y axis.
    pub fn capsule(&mut self, pose: NodePose3D, radius: f32, half_height: f32, color: Color) {
        self.emit_target(|ctx| {
            tessellate::push_capsule_3d(ctx, pose.position, pose.rotation, radius, half_height, color)
        });
    }

    /// Draw a wireframe 3D cylinder aligned with `pose`'s local Y axis.
    pub fn cylinder(&mut self, pose: NodePose3D, radius: f32, half_height: f32, color: Color) {
        self.emit_target(|ctx| {
            tessellate::push_cylinder_3d(ctx, pose.position, pose.rotation, radius, half_height, color)
        });
    }

    /// Draw a wireframe 3D cone opening from `apex` along `dir` with `angle_rad` full aperture.
    pub fn cone(&mut self, apex: Vec3, dir: Vec3, length: f32, angle_rad: f32, color: Color) {
        self.emit_target(|ctx| tessellate::push_cone_3d(ctx, apex, dir, length, angle_rad, color));
    }

    /// Draw a wireframe 3D view frustum extracted from six planes.
    pub fn frustum(&mut self, frustum: &Frustum, color: Color) {
        self.emit_target(|ctx| tessellate::push_frustum_3d(ctx, frustum, color));
    }

    /// Draw a wireframe reference plane patch at `point` perpendicular to `normal`.
    pub fn plane(&mut self, point: Vec3, normal: Vec3, size: f32, color: Color) {
        self.emit_target(|ctx| draw_3d_primitive::plane(ctx, point, normal, size, color));
    }

    /// Draw a wireframe reference plane patch defined by `plane` (`normal.dot(p) = d`).
    pub fn plane_from_plane(&mut self, plane: Plane, size: f32, color: Color) {
        let len_sq = plane.normal.length_squared();
        let (point, unit_normal) = if len_sq > 1e-12 {
            (plane.normal * (plane.d / len_sq), plane.normal / len_sq.sqrt())
        } else {
            (Vec3::ZERO, Vec3::Y)
        };
        self.plane(point, unit_normal, size, color);
    }

    /// Draw a 3D arrow with pyramidal prongs from `start` to `end`.
    pub fn arrow(&mut self, start: Vec3, end: Vec3, head_size: f32, color: Color) {
        self.emit_target(|ctx| tessellate::push_arrow(ctx, start, end, head_size, color));
    }

    /// Draw a 3D axis cross hair centered at `center`.
    pub fn cross(&mut self, center: Vec3, size: f32, color: Color) {
        self.emit_target(|ctx| draw_3d_primitive::cross(ctx, center, size, color));
    }

    /// Draw a screen-sized billboarded 3D marker glyph at `position`.
    pub fn marker(&mut self, position: Vec3, size_px: f32, shape: GizmoMarkerShape, color: Color) {
        self.emit_target(|ctx| tessellate::push_marker(ctx, position, size_px, shape, color));
    }

    /// Draw a 3D regular grid anchored at `origin` in the plane perpendicular to `normal`.
    pub fn grid(&mut self, origin: Vec3, normal: Vec3, cell_size: Vec2, cells: [u32; 2], color: Color) {
        self.emit_target(|ctx| {
            let (u, v, _) = tessellate::basis_from_normal(normal);
            tessellate::push_grid(ctx, origin, [u, v], cell_size, cells, color);
        });
    }

    /// Draw a 3D cubic Bezier curve sampled in `segments` steps.
    pub fn bezier(&mut self, p0: Vec3, p1: Vec3, p2: Vec3, p3: Vec3, segments: u32, color: Color) {
        self.emit_target(|ctx| tessellate::push_bezier(ctx, [p0, p1, p2, p3], segments, color));
    }

    /// Draw RGB XYZ local axes arrows anchored at `pose`.
    pub fn axes(&mut self, pose: NodePose3D, size: f32) {
        self.emit_target(|ctx| draw_3d_primitive::axes(ctx, pose.position, pose.rotation, size));
    }

    /// Draw indexed wireframe triangles from `vertices` and triangle `indices`.
    pub fn wire_mesh(&mut self, vertices: &[Vec3], indices: &[u32], color: Color) {
        self.emit_target(|ctx| tessellate::push_mesh_3d(ctx, vertices, indices, false, color));
    }

    /// Draw indexed filled triangles from `vertices` and triangle `indices`.
    pub fn mesh_filled(&mut self, vertices: &[Vec3], indices: &[u32], color: Color) {
        self.emit_target(|ctx| tessellate::push_mesh_3d(ctx, vertices, indices, true, color));
    }

    /// Record a deferred world-space 3D icon billboard.
    pub fn icon(&mut self, position: Vec3, asset_id: AssetId, size_px: f32, tint: Color) {
        self.emit_target(|ctx| tessellate::push_icon(ctx, position, asset_id, size_px, tint));
    }

    /// Record a deferred world-space 3D label at the default 12px font size.
    pub fn label(&mut self, position: Vec3, text: impl Into<String>, color: Color) {
        self.label_sized(position, text, 12.0, color);
    }

    /// Record a deferred world-space 3D label with an explicit pixel font size.
    pub fn label_sized(&mut self, position: Vec3, text: impl Into<String>, font_size_px: f32, color: Color) {
        let text = text.into();
        let font_size_px = font_size_px.max(1.0);
        self.emit_target(|ctx| tessellate::push_label(ctx, position, text, color, font_size_px));
    }

    /// Stamp a retained [`GizmoAsset3D`] at `pose` using the current style group, tint, and matrix.
    pub fn asset(&mut self, pose: NodePose3D, asset: &GizmoAsset3D) {
        if asset.is_empty() {
            return;
        }
        let pose_mat = pose.to_mat4();
        self.recorder.emit(|batch, style, mat, _| {
            batch.extend_filtered(
                &asset.batch,
                &GizmoBatchTransform {
                    matrix: mat * pose_mat,
                    tint: Some(style.color),
                    layer_override: Some(style.layer_mask),
                    is_2d_override: Some(false),
                    ..Default::default()
                },
            );
        });
    }

    /// Collect immediate and active timed primitives into `out`, filtered by `config`.
    pub fn collect_into(&self, config: &GizmoConfigStore, out: &mut GizmoPrimitiveBatch) {
        self.recorder.collect_into(config, out);
    }

    /// Advance timed timers by `delta_secs` and clear single-frame immediate buffers.
    pub fn tick_and_clear_immediate(&mut self, delta_secs: f32) {
        self.recorder.tick_and_clear_immediate(delta_secs);
    }

    /// Remove all immediate and timed primitives.
    pub fn clear_all(&mut self) {
        self.recorder.clear_all();
    }

    /// Number of active timed primitive buckets.
    #[must_use]
    pub fn timed_bucket_count(&self) -> usize {
        self.recorder.timed_count()
    }

    /// Number of queued segments (immediate + active timed).
    #[must_use]
    pub fn segment_count(&self) -> usize {
        self.recorder.total_segments()
    }

    /// Number of queued triangles (immediate + active timed).
    #[must_use]
    pub fn triangle_count(&self) -> usize {
        self.recorder.total_triangles()
    }

    /// Number of queued markers (immediate + active timed).
    #[must_use]
    pub fn marker_count(&self) -> usize {
        self.recorder.total_markers()
    }

    /// Returns `true` when no primitives (immediate or timed) are queued.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.recorder.total_segments() == 0
            && self.recorder.total_triangles() == 0
            && self.recorder.total_markers() == 0
            && self.recorder.timed_count() == 0
    }
}

impl Resource for Gizmos3D {}

pub(crate) mod draw_3d_primitive {
    use core::f32::consts::TAU;

    use super::*;

    pub(crate) fn polyline(ctx: &mut TessellateTarget<'_>, points: &[Vec3], closed: bool, color: Color) {
        tessellate::push_polyline(ctx, points, closed, color);
    }

    pub(crate) fn circle(
        ctx: &mut TessellateTarget<'_>,
        center: Vec3,
        normal: Vec3,
        radius: f32,
        filled: bool,
        color: Color,
    ) {
        let (u, _, _) = tessellate::basis_from_normal(normal);
        tessellate::push_arc_3d(ctx, center, normal, u, radius, [0.0, TAU], (filled, color));
    }

    pub(crate) fn plane(ctx: &mut TessellateTarget<'_>, point: Vec3, normal: Vec3, size: f32, color: Color) {
        let (u, v, n) = tessellate::basis_from_normal(normal);
        let h = size * 0.5;
        let corners = [
            point - u * h - v * h,
            point + u * h - v * h,
            point + u * h + v * h,
            point - u * h + v * h,
        ];
        let saved = ctx.style;
        ctx.style = saved.with_cap(GizmoCap::None);
        tessellate::push_polyline(ctx, &corners, true, color);
        ctx.style = saved;
        tessellate::push_arrow(ctx, point, point + n * (size * 0.5), (size * 0.12).max(0.05), color);
    }

    pub(crate) fn cross(ctx: &mut TessellateTarget<'_>, center: Vec3, size: f32, color: Color) {
        let h = size * 0.5;
        let saved = ctx.style;
        ctx.style = saved.with_cap(GizmoCap::None);
        for axis in [Vec3::X, Vec3::Y, Vec3::Z] {
            tessellate::push_polyline(ctx, &[center - axis * h, center + axis * h], false, color);
        }
        ctx.style = saved;
    }

    pub(crate) fn axes(ctx: &mut TessellateTarget<'_>, origin: Vec3, rot: Quat, size: f32) {
        let head = (size * 0.18).max(0.05);
        tessellate::push_arrow(
            ctx,
            origin,
            origin + rot * Vec3::X * size,
            head,
            Color::new(0.96, 0.31, 0.33, 1.0),
        );
        tessellate::push_arrow(
            ctx,
            origin,
            origin + rot * Vec3::Y * size,
            head,
            Color::new(0.34, 0.83, 0.39, 1.0),
        );
        tessellate::push_arrow(
            ctx,
            origin,
            origin + rot * Vec3::Z * size,
            head,
            Color::new(0.31, 0.55, 1.00, 1.0),
        );
    }
}
