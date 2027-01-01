use acacia_app::RenderLayerMask;
use acacia_core::engine::{ToGlam, glam_slice};
use acacia_core::{Aabb3D, Color, Frustum, Matrix4x4, NodePose3D, Quaternion, TextureRef, Vector2, Vector3};
use acacia_ecs::Resource;
use glam::{Quat, Vec3};

use crate::recorder::{
    GizmoRecorder, define_gizmo_scope, style_with_cap, style_with_color, style_with_dash_period, style_with_depth_mode,
    style_with_duration, style_with_group, style_with_join, style_with_line_style, style_with_line_width,
};
use crate::retained::RetainedGizmo3D;
use crate::stream::GizmoBatchTransform;
use crate::style::{GizmoCap, GizmoDepthMode, GizmoGroup, GizmoLineJoin, GizmoLineStyle, GizmoMarkerShape, GizmoStyle};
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
    pub fn with_layer_mask(&mut self, layer_mask: RenderLayerMask) -> GizmoScope3D<'_, Self> {
        let style = self.recorder.current_style().with_layer_mask(layer_mask);
        GizmoScope3D::style(self, style)
    }

    /// Push `pose` onto the transform stack and restore it when the guard drops.
    pub fn with_pose(&mut self, pose: NodePose3D) -> GizmoScope3D<'_, Self> {
        GizmoScope3D::matrix(self, pose.to_matrix().to_glam())
    }

    /// Push a 4x4 transform matrix onto the transform stack.
    pub fn with_matrix(&mut self, matrix: Matrix4x4) -> GizmoScope3D<'_, Self> {
        GizmoScope3D::matrix(self, matrix.to_glam())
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
    pub fn push_matrix(&mut self, matrix: Matrix4x4) {
        self.recorder.push_matrix(matrix.to_glam());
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
    pub fn triangle(&mut self, a: Vector3, b: Vector3, c: Vector3, color: Color) {
        self.emit_target(|ctx| tessellate::push_triangle(ctx, a.to_glam(), b.to_glam(), c.to_glam(), color));
    }

    /// Draw a 3D line segment between `a` and `b`.
    pub fn line(&mut self, a: Vector3, b: Vector3, color: Color) {
        self.emit_target(|ctx| draw3d_primitive::polyline(ctx, &[a.to_glam(), b.to_glam()], false, color));
    }

    /// Draw a 3D ray from `origin` along `dir`.
    pub fn ray(&mut self, origin: Vector3, dir: Vector3, color: Color) {
        self.emit_target(|ctx| {
            draw3d_primitive::polyline(ctx, &[origin.to_glam(), (origin + dir).to_glam()], false, color)
        });
    }

    /// Draw a 3D open or closed polyline through `points`.
    pub fn polyline(&mut self, points: &[Vector3], closed: bool, color: Color) {
        self.emit_target(|ctx| draw3d_primitive::polyline(ctx, glam_slice(points), closed, color));
    }

    /// Draw a 3D wireframe circle in the plane perpendicular to `normal`.
    pub fn circle(&mut self, center: Vector3, normal: Vector3, radius: f32, color: Color) {
        self.emit_target(|ctx| draw3d_primitive::circle(ctx, center.to_glam(), normal.to_glam(), radius, false, color));
    }

    /// Draw a 3D filled disc in the plane perpendicular to `normal`.
    pub fn circle_filled(&mut self, center: Vector3, normal: Vector3, radius: f32, color: Color) {
        self.emit_target(|ctx| draw3d_primitive::circle(ctx, center.to_glam(), normal.to_glam(), radius, true, color));
    }

    /// Draw a 3D circular arc around `center` starting along `start_dir` spanning `sweep_rad`.
    pub fn arc(
        &mut self,
        center: Vector3,
        normal: Vector3,
        start_dir: Vector3,
        radius: f32,
        sweep_rad: f32,
        color: Color,
    ) {
        self.emit_target(|ctx| {
            tessellate::push_arc_3d(
                ctx,
                center.to_glam(),
                normal.to_glam(),
                start_dir.to_glam(),
                radius,
                [0.0, sweep_rad],
                (false, color),
            );
        });
    }

    /// Draw a filled 3D circular pie sector around `center` starting along `start_dir` spanning `sweep_rad`.
    pub fn sector(
        &mut self,
        center: Vector3,
        normal: Vector3,
        start_dir: Vector3,
        radius: f32,
        sweep_rad: f32,
        color: Color,
    ) {
        self.emit_target(|ctx| {
            tessellate::push_arc_3d(
                ctx,
                center.to_glam(),
                normal.to_glam(),
                start_dir.to_glam(),
                radius,
                [0.0, sweep_rad],
                (true, color),
            );
        });
    }

    /// Draw an oriented wireframe 3D box at `pose` with full `size`.
    pub fn wire_box(&mut self, pose: NodePose3D, size: Vector3, color: Color) {
        self.emit_target(|ctx| {
            tessellate::push_box_3d(
                ctx,
                pose.position.to_glam(),
                pose.rotation.to_glam(),
                size.to_glam() * pose.scale.to_glam(),
                false,
                color,
            );
        });
    }

    /// Draw an oriented filled 3D box at `pose` with full `size`.
    pub fn box_filled(&mut self, pose: NodePose3D, size: Vector3, color: Color) {
        self.emit_target(|ctx| {
            tessellate::push_box_3d(
                ctx,
                pose.position.to_glam(),
                pose.rotation.to_glam(),
                size.to_glam() * pose.scale.to_glam(),
                true,
                color,
            );
        });
    }

    /// Draw an axis-aligned 3D bounding box.
    pub fn aabb(&mut self, bounds: Aabb3D, color: Color) {
        if bounds.is_empty() {
            return;
        }
        self.wire_box(
            NodePose3D::new(bounds.center(), Quaternion::IDENTITY, Vector3::ONE),
            bounds.size(),
            color,
        );
    }

    /// Draw a 3D wireframe sphere.
    pub fn wire_sphere(&mut self, center: Vector3, radius: f32, color: Color) {
        self.emit_target(|ctx| tessellate::push_sphere_3d(ctx, center.to_glam(), radius, false, color));
    }

    /// Draw a 3D filled sphere.
    pub fn sphere_filled(&mut self, center: Vector3, radius: f32, color: Color) {
        self.emit_target(|ctx| tessellate::push_sphere_3d(ctx, center.to_glam(), radius, true, color));
    }

    /// Draw a wireframe 3D capsule aligned with `pose`'s local Y axis.
    pub fn capsule(&mut self, pose: NodePose3D, radius: f32, half_height: f32, color: Color) {
        self.emit_target(|ctx| {
            tessellate::push_capsule_3d(
                ctx,
                pose.position.to_glam(),
                pose.rotation.to_glam(),
                radius,
                half_height,
                color,
            )
        });
    }

    /// Draw a wireframe 3D cylinder aligned with `pose`'s local Y axis.
    pub fn cylinder(&mut self, pose: NodePose3D, radius: f32, half_height: f32, color: Color) {
        self.emit_target(|ctx| {
            tessellate::push_cylinder_3d(
                ctx,
                pose.position.to_glam(),
                pose.rotation.to_glam(),
                radius,
                half_height,
                color,
            )
        });
    }

    /// Draw a wireframe 3D cone opening from `apex` along `dir` with `angle_rad` full aperture.
    pub fn cone(&mut self, apex: Vector3, dir: Vector3, length: f32, angle_rad: f32, color: Color) {
        self.emit_target(|ctx| tessellate::push_cone_3d(ctx, apex.to_glam(), dir.to_glam(), length, angle_rad, color));
    }

    /// Draw a wireframe 3D view frustum extracted from six planes.
    pub fn frustum(&mut self, frustum: &Frustum, color: Color) {
        self.emit_target(|ctx| tessellate::push_frustum_3d(ctx, frustum, color));
    }

    /// Draw a wireframe reference plane patch at `point` perpendicular to `normal`.
    pub fn plane(&mut self, point: Vector3, normal: Vector3, size: f32, color: Color) {
        self.emit_target(|ctx| draw3d_primitive::plane(ctx, point.to_glam(), normal.to_glam(), size, color));
    }

    /// Draw a 3D arrow with pyramidal prongs from `start` to `end`.
    pub fn arrow(&mut self, start: Vector3, end: Vector3, head_size: f32, color: Color) {
        self.emit_target(|ctx| tessellate::push_arrow(ctx, start.to_glam(), end.to_glam(), head_size, color));
    }

    /// Draw a 3D axis cross hair centered at `center`.
    pub fn cross(&mut self, center: Vector3, size: f32, color: Color) {
        self.emit_target(|ctx| draw3d_primitive::cross(ctx, center.to_glam(), size, color));
    }

    /// Draw a screen-sized billboarded 3D marker glyph at `position`.
    pub fn marker(&mut self, position: Vector3, size_px: f32, shape: GizmoMarkerShape, color: Color) {
        self.emit_target(|ctx| tessellate::push_marker(ctx, position.to_glam(), size_px, shape, color));
    }

    /// Draw a 3D regular grid anchored at `origin` in the plane perpendicular to `normal`.
    pub fn grid(
        &mut self,
        origin: Vector3,
        normal: Vector3,
        cell_size: Vector2,
        cells_x: u32,
        cells_y: u32,
        color: Color,
    ) {
        self.emit_target(|ctx| {
            let (u, v, _) = tessellate::basis_from_normal(normal.to_glam());
            tessellate::push_grid(
                ctx,
                origin.to_glam(),
                [u, v],
                cell_size.to_glam(),
                [cells_x, cells_y],
                color,
            );
        });
    }

    /// Draw a 3D cubic Bezier curve sampled in `segments` steps.
    pub fn bezier(&mut self, p0: Vector3, p1: Vector3, p2: Vector3, p3: Vector3, segments: u32, color: Color) {
        self.emit_target(|ctx| {
            tessellate::push_bezier(
                ctx,
                [p0.to_glam(), p1.to_glam(), p2.to_glam(), p3.to_glam()],
                segments,
                color,
            )
        });
    }

    /// Draw RGB XYZ local axes arrows anchored at `pose`.
    pub fn axes(&mut self, pose: NodePose3D, size: f32) {
        self.emit_target(|ctx| draw3d_primitive::axes(ctx, pose.position.to_glam(), pose.rotation.to_glam(), size));
    }

    /// Draw indexed wireframe triangles from `vertices` and triangle `indices`.
    pub fn wire_mesh(&mut self, vertices: &[Vector3], indices: &[u32], color: Color) {
        self.emit_target(|ctx| tessellate::push_mesh_3d(ctx, glam_slice(vertices), indices, false, color));
    }

    /// Draw indexed filled triangles from `vertices` and triangle `indices`.
    pub fn mesh_filled(&mut self, vertices: &[Vector3], indices: &[u32], color: Color) {
        self.emit_target(|ctx| tessellate::push_mesh_3d(ctx, glam_slice(vertices), indices, true, color));
    }

    /// Record a deferred world-space 3D icon billboard of `texture`; a nil texture records nothing.
    pub fn icon(&mut self, position: Vector3, texture: TextureRef, size_px: f32, tint: Color) {
        self.emit_target(|ctx| tessellate::push_icon(ctx, position.to_glam(), texture, size_px, tint));
    }

    /// Record a deferred world-space 3D label with an explicit pixel font size.
    pub fn label(&mut self, position: Vector3, text: impl Into<String>, color: Color, font_size_px: f32) {
        let text = text.into();
        let font_size_px = font_size_px.max(1.0);
        self.emit_target(|ctx| tessellate::push_label(ctx, position.to_glam(), text, color, font_size_px));
    }

    /// Stamp a [`RetainedGizmo3D`] at `pose` using the current style group, tint, and matrix.
    pub fn stamp(&mut self, pose: NodePose3D, gizmo: &RetainedGizmo3D) {
        if gizmo.is_empty() {
            return;
        }
        let pose_mat = pose.to_matrix().to_glam();
        self.recorder.emit(|batch, style, mat, _| {
            batch.extend_filtered(
                &gizmo.batch,
                &GizmoBatchTransform {
                    matrix: mat * pose_mat,
                    tint: Some(style.color),
                    layer_override: Some(style.layer_mask.value()),
                    is_2d_override: Some(false),
                    ..Default::default()
                },
            );
        });
    }

    #[cfg(test)]
    pub(crate) fn collect_into(
        &self,
        config: &crate::config::GizmoConfigStore,
        out: &mut crate::stream::GizmoPrimitiveBatch,
    ) {
        self.recorder.collect_into(config, out);
    }

    #[cfg(test)]
    pub(crate) fn tick_and_clear_immediate(&mut self, delta_secs: f32) {
        self.recorder.tick_and_clear_immediate(delta_secs);
    }

    /// Remove all immediate and timed primitives.
    pub fn clear(&mut self) {
        self.recorder.clear_all();
    }
}

impl Resource for Gizmos3D {}

pub(crate) mod draw3d_primitive {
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
