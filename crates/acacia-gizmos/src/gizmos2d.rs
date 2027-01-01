use acacia_core::engine::{ToGlam, glam_slice};
use core::f32::consts::TAU;

use acacia_app::RenderLayerMask;
use acacia_core::{Color, Matrix3x2, NodePose2D, Rect, TextureRef, Vector2};
use acacia_ecs::Resource;
use glam::{Vec2, Vec3};

use crate::recorder::{
    GizmoRecorder, define_gizmo_scope, style_with_cap, style_with_color, style_with_dash_period, style_with_depth_mode,
    style_with_duration, style_with_group, style_with_join, style_with_line_style, style_with_line_width,
};
use crate::retained::{RetainedGizmo2D, affine2_to_mat4};
use crate::stream::GizmoBatchTransform;
use crate::style::{GizmoCap, GizmoDepthMode, GizmoGroup, GizmoLineJoin, GizmoLineStyle, GizmoMarkerShape, GizmoStyle};
use crate::tessellate::{self, TessellateTarget};

define_gizmo_scope!(
    GizmoScope2D,
    Gizmos2D,
    GizmoScopeTarget2D,
    "RAII scope guard restoring [`GizmoStyle`] or matrix state on a 2D gizmo target when dropped."
);

/// World resource for immediate and timed 2D debug/editor gizmo drawing.
#[derive(Clone, Debug)]
pub struct Gizmos2D {
    pub(crate) recorder: GizmoRecorder,
}

impl Default for Gizmos2D {
    fn default() -> Self {
        Self::new()
    }
}

impl Gizmos2D {
    /// Create an empty 2D gizmo collector.
    #[must_use]
    pub fn new() -> Self {
        Self {
            recorder: GizmoRecorder::new(true),
        }
    }

    /// Push `style` onto the stack and restore the previous style when the guard drops.
    pub fn with_style(&mut self, style: GizmoStyle) -> GizmoScope2D<'_, Self> {
        GizmoScope2D::style(self, style)
    }

    /// Push a style override with `color` tint (`Color::WHITE` leaves explicit colors unchanged).
    pub fn with_color(&mut self, color: Color) -> GizmoScope2D<'_, Self> {
        let style = style_with_color(self.recorder.current_style(), color);
        GizmoScope2D::style(self, style)
    }

    /// Push a style override with stroke width in logical pixels.
    pub fn with_line_width(&mut self, line_width_px: f32) -> GizmoScope2D<'_, Self> {
        let style = style_with_line_width(self.recorder.current_style(), line_width_px);
        GizmoScope2D::style(self, style)
    }

    /// Push a depth testing override.
    pub fn with_depth_mode(&mut self, depth_mode: GizmoDepthMode) -> GizmoScope2D<'_, Self> {
        let style = style_with_depth_mode(self.recorder.current_style(), depth_mode);
        GizmoScope2D::style(self, style)
    }

    /// Push a line dash pattern override.
    pub fn with_line_style(&mut self, line_style: GizmoLineStyle) -> GizmoScope2D<'_, Self> {
        let style = style_with_line_style(self.recorder.current_style(), line_style);
        GizmoScope2D::style(self, style)
    }

    /// Push a polyline corner join override.
    pub fn with_join(&mut self, join: GizmoLineJoin) -> GizmoScope2D<'_, Self> {
        let style = style_with_join(self.recorder.current_style(), join);
        GizmoScope2D::style(self, style)
    }

    /// Push an endpoint cap override.
    pub fn with_cap(&mut self, cap: GizmoCap) -> GizmoScope2D<'_, Self> {
        let style = style_with_cap(self.recorder.current_style(), cap);
        GizmoScope2D::style(self, style)
    }

    /// Push a dash cycle period override in logical pixels.
    pub fn with_dash_period(&mut self, dash_period_px: f32) -> GizmoScope2D<'_, Self> {
        let style = style_with_dash_period(self.recorder.current_style(), dash_period_px);
        GizmoScope2D::style(self, style)
    }

    /// Push a retention duration in seconds (`0` = current frame only).
    pub fn with_duration(&mut self, duration_secs: f32) -> GizmoScope2D<'_, Self> {
        let style = style_with_duration(self.recorder.current_style(), duration_secs);
        GizmoScope2D::style(self, style)
    }

    /// Push a logical visibility group override.
    pub fn with_group(&mut self, group: GizmoGroup) -> GizmoScope2D<'_, Self> {
        let style = style_with_group(self.recorder.current_style(), group);
        GizmoScope2D::style(self, style)
    }

    /// Push a camera culling layer mask override.
    pub fn with_layer_mask(&mut self, layer_mask: RenderLayerMask) -> GizmoScope2D<'_, Self> {
        let style = self.recorder.current_style().with_layer_mask(layer_mask);
        GizmoScope2D::style(self, style)
    }

    /// Push `pose` onto the transform stack and restore it when the guard drops.
    pub fn with_pose(&mut self, pose: NodePose2D) -> GizmoScope2D<'_, Self> {
        GizmoScope2D::matrix(self, affine2_to_mat4(pose.to_matrix().to_glam()))
    }

    /// Push an affine transform matrix onto the transform stack.
    pub fn with_matrix(&mut self, matrix: Matrix3x2) -> GizmoScope2D<'_, Self> {
        GizmoScope2D::matrix(self, affine2_to_mat4(matrix.to_glam()))
    }

    /// Push an explicit style without a scope guard. Pair with [`Self::pop_style`].
    pub fn push_style(&mut self, style: GizmoStyle) {
        self.recorder.push_style(style);
    }

    /// Pop the top style override, returning `false` if only the base default remains.
    pub fn pop_style(&mut self) -> bool {
        self.recorder.pop_style()
    }

    /// Push an explicit affine matrix without a scope guard. Pair with [`Self::pop_matrix`].
    pub fn push_matrix(&mut self, matrix: Matrix3x2) {
        self.recorder.push_matrix(affine2_to_mat4(matrix.to_glam()));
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

    /// Draw a filled 2D triangle with vertices `a`, `b`, `c`.
    pub fn triangle(&mut self, a: Vector2, b: Vector2, c: Vector2, color: Color) {
        self.emit_target(|ctx| {
            tessellate::push_triangle(
                ctx,
                a.to_glam().extend(0.0),
                b.to_glam().extend(0.0),
                c.to_glam().extend(0.0),
                color,
            )
        });
    }

    /// Draw a 2D line segment between `a` and `b`.
    pub fn line(&mut self, a: Vector2, b: Vector2, color: Color) {
        self.emit_target(|ctx| draw2d_primitive::polyline(ctx, &[a.to_glam(), b.to_glam()], false, color));
    }

    /// Draw a 2D ray from `origin` along `dir`.
    pub fn ray(&mut self, origin: Vector2, dir: Vector2, color: Color) {
        self.emit_target(|ctx| {
            draw2d_primitive::polyline(ctx, &[origin.to_glam(), (origin + dir).to_glam()], false, color)
        });
    }

    /// Draw a 2D open or closed polyline through `points`.
    pub fn polyline(&mut self, points: &[Vector2], closed: bool, color: Color) {
        self.emit_target(|ctx| draw2d_primitive::polyline(ctx, glam_slice(points), closed, color));
    }

    /// Draw a wireframe 2D circle.
    pub fn circle(&mut self, center: Vector2, radius: f32, color: Color) {
        self.emit_target(|ctx| draw2d_primitive::circle(ctx, center.to_glam(), radius, false, color));
    }

    /// Draw a filled 2D circle.
    pub fn circle_filled(&mut self, center: Vector2, radius: f32, color: Color) {
        self.emit_target(|ctx| draw2d_primitive::circle(ctx, center.to_glam(), radius, true, color));
    }

    /// Draw a 2D circular arc starting at `start_angle_rad` spanning `sweep_rad`.
    pub fn arc(&mut self, center: Vector2, radius: f32, start_angle_rad: f32, sweep_rad: f32, color: Color) {
        self.emit_target(|ctx| {
            draw2d_primitive::arc(
                ctx,
                center.to_glam(),
                radius,
                [start_angle_rad, sweep_rad],
                false,
                color,
            );
        });
    }

    /// Draw a filled 2D pie sector starting at `start_angle_rad` spanning `sweep_rad`.
    pub fn sector(&mut self, center: Vector2, radius: f32, start_angle_rad: f32, sweep_rad: f32, color: Color) {
        self.emit_target(|ctx| {
            draw2d_primitive::arc(ctx, center.to_glam(), radius, [start_angle_rad, sweep_rad], true, color);
        });
    }

    /// Draw a filled 2D annulus (ring band) between `inner_radius` and `outer_radius`.
    pub fn annulus(
        &mut self,
        center: Vector2,
        inner_radius: f32,
        outer_radius: f32,
        start_angle_rad: f32,
        sweep_rad: f32,
        color: Color,
    ) {
        self.emit_target(|ctx| {
            tessellate::push_annulus_2d(
                ctx,
                center.to_glam(),
                [inner_radius, outer_radius],
                [start_angle_rad, sweep_rad],
                color,
            );
        });
    }

    /// Draw an oriented wireframe 2D rectangle centered at `center`.
    pub fn rect(&mut self, center: Vector2, size: Vector2, angle_rad: f32, color: Color) {
        self.emit_target(|ctx| draw2d_primitive::rect(ctx, center.to_glam(), size.to_glam(), angle_rad, false, color));
    }

    /// Draw an oriented filled 2D rectangle centered at `center`.
    pub fn rect_filled(&mut self, center: Vector2, size: Vector2, angle_rad: f32, color: Color) {
        self.emit_target(|ctx| draw2d_primitive::rect(ctx, center.to_glam(), size.to_glam(), angle_rad, true, color));
    }

    /// Draw an axis-aligned 2D bounding box.
    pub fn aabb(&mut self, bounds: Rect, color: Color) {
        if bounds.is_empty() {
            return;
        }
        self.rect(bounds.center(), bounds.size(), 0.0, color);
    }

    /// Draw a wireframe 2D capsule centered at `center`.
    pub fn capsule(&mut self, center: Vector2, radius: f32, half_height: f32, angle_rad: f32, color: Color) {
        self.emit_target(|ctx| {
            tessellate::push_capsule_2d(ctx, center.to_glam(), radius, half_height, angle_rad, color)
        });
    }

    /// Draw a closed 2D polygon outline.
    pub fn polygon(&mut self, points: &[Vector2], color: Color) {
        self.emit_target(|ctx| draw2d_primitive::polygon(ctx, glam_slice(points), false, color));
    }

    /// Draw a filled convex/fan 2D polygon.
    pub fn polygon_filled(&mut self, points: &[Vector2], color: Color) {
        self.emit_target(|ctx| draw2d_primitive::polygon(ctx, glam_slice(points), true, color));
    }

    /// Draw a 2D arrow with chevron head from `start` to `end`.
    pub fn arrow(&mut self, start: Vector2, end: Vector2, head_size: f32, color: Color) {
        self.emit_target(|ctx| {
            tessellate::push_arrow(
                ctx,
                start.to_glam().extend(0.0),
                end.to_glam().extend(0.0),
                head_size,
                color,
            )
        });
    }

    /// Draw a 2D cross hair centered at `center`.
    pub fn cross(&mut self, center: Vector2, size: f32, color: Color) {
        self.emit_target(|ctx| draw2d_primitive::cross(ctx, center.to_glam(), size, color));
    }

    /// Draw a screen-sized billboarded 2D marker glyph at `position`.
    pub fn marker(&mut self, position: Vector2, size_px: f32, shape: GizmoMarkerShape, color: Color) {
        self.emit_target(|ctx| tessellate::push_marker(ctx, position.to_glam().extend(0.0), size_px, shape, color));
    }

    /// Draw a 2D regular grid centered at `center`.
    pub fn grid(&mut self, center: Vector2, cell_size: Vector2, cells_x: u32, cells_y: u32, color: Color) {
        self.emit_target(|ctx| {
            tessellate::push_grid(
                ctx,
                center.to_glam().extend(0.0),
                [Vec3::X, Vec3::Y],
                cell_size.to_glam(),
                [cells_x, cells_y],
                color,
            );
        });
    }

    /// Draw a cubic Bezier curve sampled in `segments` steps.
    pub fn bezier(&mut self, p0: Vector2, p1: Vector2, p2: Vector2, p3: Vector2, segments: u32, color: Color) {
        let ctrl = [
            p0.to_glam().extend(0.0),
            p1.to_glam().extend(0.0),
            p2.to_glam().extend(0.0),
            p3.to_glam().extend(0.0),
        ];
        self.emit_target(|ctx| tessellate::push_bezier(ctx, ctrl, segments, color));
    }

    /// Draw red/green XY local axes arrows anchored at `pose`.
    pub fn axes(&mut self, pose: NodePose2D, size: f32) {
        self.emit_target(|ctx| draw2d_primitive::axes(ctx, pose.position.to_glam(), pose.rotation, size));
    }

    /// Record a deferred world-space 2D icon billboard of `texture`; a nil texture records nothing.
    pub fn icon(&mut self, position: Vector2, texture: TextureRef, size_px: f32, tint: Color) {
        self.emit_target(|ctx| tessellate::push_icon(ctx, position.to_glam().extend(0.0), texture, size_px, tint));
    }

    /// Record a deferred world-space 2D label with an explicit pixel font size.
    pub fn label(&mut self, position: Vector2, text: impl Into<String>, color: Color, font_size_px: f32) {
        let text = text.into();
        let font_size_px = font_size_px.max(1.0);
        self.emit_target(|ctx| tessellate::push_label(ctx, position.to_glam().extend(0.0), text, color, font_size_px));
    }

    /// Stamp a [`RetainedGizmo2D`] at `pose` using the current style group, tint, and matrix.
    pub fn stamp(&mut self, pose: NodePose2D, gizmo: &RetainedGizmo2D) {
        if gizmo.is_empty() {
            return;
        }
        let pose_mat = affine2_to_mat4(pose.to_matrix().to_glam());
        self.recorder.emit(|batch, style, mat, _| {
            batch.extend_filtered(
                &gizmo.batch,
                &GizmoBatchTransform {
                    matrix: mat * pose_mat,
                    tint: Some(style.color),
                    layer_override: Some(style.layer_mask.value()),
                    is_2d_override: Some(true),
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

    /// Remove all immediate and timed primitives.
    pub fn clear(&mut self) {
        self.recorder.clear_all();
    }
}

impl Resource for Gizmos2D {}

pub(crate) mod draw2d_primitive {
    use super::*;

    pub(crate) fn polyline(ctx: &mut TessellateTarget<'_>, points: &[Vec2], closed: bool, color: Color) {
        let pts: Vec<Vec3> = points.iter().map(|p| p.extend(0.0)).collect();
        tessellate::push_polyline(ctx, &pts, closed, color);
    }

    pub(crate) fn circle(ctx: &mut TessellateTarget<'_>, center: Vec2, radius: f32, filled: bool, color: Color) {
        arc(ctx, center, radius, [0.0, TAU], filled, color);
    }

    pub(crate) fn arc(
        ctx: &mut TessellateTarget<'_>,
        center: Vec2,
        radius: f32,
        angles: [f32; 2],
        filled: bool,
        color: Color,
    ) {
        let (s, c) = angles[0].sin_cos();
        tessellate::push_arc_3d(
            ctx,
            center.extend(0.0),
            Vec3::Z,
            Vec3::new(c, s, 0.0),
            radius,
            angles,
            (filled, color),
        );
    }

    pub(crate) fn rect(
        ctx: &mut TessellateTarget<'_>,
        center: Vec2,
        size: Vec2,
        angle_rad: f32,
        filled: bool,
        color: Color,
    ) {
        tessellate::push_rect_2d(ctx, center, size, angle_rad, filled, color);
    }

    pub(crate) fn polygon(ctx: &mut TessellateTarget<'_>, points: &[Vec2], filled: bool, color: Color) {
        if points.len() < 3 {
            return;
        }
        let pts: Vec<Vec3> = points.iter().map(|p| p.extend(0.0)).collect();
        if filled {
            let centroid = pts.iter().copied().sum::<Vec3>() / pts.len() as f32;
            tessellate::push_triangle_fan(ctx, centroid, &pts, true, color);
        } else {
            tessellate::push_polyline(ctx, &pts, true, color);
        }
    }

    pub(crate) fn cross(ctx: &mut TessellateTarget<'_>, center: Vec2, size: f32, color: Color) {
        let h = size * 0.5;
        let saved = ctx.style;
        ctx.style = saved.with_cap(GizmoCap::None);
        tessellate::push_polyline(
            ctx,
            &[
                Vec3::new(center.x - h, center.y, 0.0),
                Vec3::new(center.x + h, center.y, 0.0),
            ],
            false,
            color,
        );
        tessellate::push_polyline(
            ctx,
            &[
                Vec3::new(center.x, center.y - h, 0.0),
                Vec3::new(center.x, center.y + h, 0.0),
            ],
            false,
            color,
        );
        ctx.style = saved;
    }

    pub(crate) fn axes(ctx: &mut TessellateTarget<'_>, origin: Vec2, rotation_rad: f32, size: f32) {
        let (s, c) = rotation_rad.sin_cos();
        let x_dir = Vec2::new(c, s) * size;
        let y_dir = Vec2::new(-s, c) * size;
        let head = (size * 0.2).max(0.05);
        tessellate::push_arrow(
            ctx,
            origin.extend(0.0),
            (origin + x_dir).extend(0.0),
            head,
            Color::new(0.96, 0.31, 0.33, 1.0),
        );
        tessellate::push_arrow(
            ctx,
            origin.extend(0.0),
            (origin + y_dir).extend(0.0),
            head,
            Color::new(0.34, 0.83, 0.39, 1.0),
        );
    }
}
