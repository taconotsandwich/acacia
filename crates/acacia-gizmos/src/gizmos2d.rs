use core::f32::consts::TAU;

use acacia_core::{Aabb2D, AssetId, Color, NodePose2D};
use acacia_ecs::Resource;
use glam::{Affine2, Vec2, Vec3};

use crate::asset::{GizmoAsset2D, affine2_to_mat4};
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

    /// Enable or disable recording into `Gizmos2D`.
    pub fn set_enabled(&mut self, enabled: bool) {
        self.recorder.enabled = enabled;
    }

    /// Returns `true` when `Gizmos2D` is recording draws.
    #[must_use]
    pub fn is_enabled(&self) -> bool {
        self.recorder.enabled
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
    pub fn with_layer_mask(&mut self, layer_mask: u32) -> GizmoScope2D<'_, Self> {
        let style = self.recorder.current_style().with_layer_mask(layer_mask);
        GizmoScope2D::style(self, style)
    }

    /// Push `pose` onto the transform stack and restore it when the guard drops.
    pub fn with_pose(&mut self, pose: NodePose2D) -> GizmoScope2D<'_, Self> {
        GizmoScope2D::matrix(self, affine2_to_mat4(pose.to_affine()))
    }

    /// Push an affine transform matrix onto the transform stack.
    pub fn with_matrix(&mut self, matrix: Affine2) -> GizmoScope2D<'_, Self> {
        GizmoScope2D::matrix(self, affine2_to_mat4(matrix))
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
    pub fn push_matrix(&mut self, matrix: Affine2) {
        self.recorder.push_matrix(affine2_to_mat4(matrix));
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
    pub fn triangle(&mut self, a: Vec2, b: Vec2, c: Vec2, color: Color) {
        self.emit_target(|ctx| tessellate::push_triangle(ctx, a.extend(0.0), b.extend(0.0), c.extend(0.0), color));
    }

    /// Draw a 2D line segment between `a` and `b`.
    pub fn line(&mut self, a: Vec2, b: Vec2, color: Color) {
        self.emit_target(|ctx| draw_2d_primitive::polyline(ctx, &[a, b], false, color));
    }

    /// Draw a 2D ray from `origin` along `dir`.
    pub fn ray(&mut self, origin: Vec2, dir: Vec2, color: Color) {
        self.emit_target(|ctx| draw_2d_primitive::polyline(ctx, &[origin, origin + dir], false, color));
    }

    /// Draw a 2D open or closed polyline through `points`.
    pub fn polyline(&mut self, points: &[Vec2], closed: bool, color: Color) {
        self.emit_target(|ctx| draw_2d_primitive::polyline(ctx, points, closed, color));
    }

    /// Draw a wireframe 2D circle.
    pub fn circle(&mut self, center: Vec2, radius: f32, color: Color) {
        self.emit_target(|ctx| draw_2d_primitive::circle(ctx, center, radius, false, color));
    }

    /// Draw a filled 2D circle.
    pub fn circle_filled(&mut self, center: Vec2, radius: f32, color: Color) {
        self.emit_target(|ctx| draw_2d_primitive::circle(ctx, center, radius, true, color));
    }

    /// Draw a 2D circular arc starting at `start_angle_rad` spanning `sweep_rad`.
    pub fn arc(&mut self, center: Vec2, radius: f32, start_angle_rad: f32, sweep_rad: f32, color: Color) {
        self.emit_target(|ctx| {
            draw_2d_primitive::arc(ctx, center, radius, [start_angle_rad, sweep_rad], false, color);
        });
    }

    /// Draw a filled 2D pie sector starting at `start_angle_rad` spanning `sweep_rad`.
    pub fn sector(&mut self, center: Vec2, radius: f32, start_angle_rad: f32, sweep_rad: f32, color: Color) {
        self.emit_target(|ctx| {
            draw_2d_primitive::arc(ctx, center, radius, [start_angle_rad, sweep_rad], true, color);
        });
    }

    /// Draw a filled 2D annulus (ring band) between `inner_radius` and `outer_radius`.
    pub fn annulus(
        &mut self,
        center: Vec2,
        inner_radius: f32,
        outer_radius: f32,
        start_angle_rad: f32,
        sweep_rad: f32,
        color: Color,
    ) {
        self.emit_target(|ctx| {
            tessellate::push_annulus_2d(
                ctx,
                center,
                [inner_radius, outer_radius],
                [start_angle_rad, sweep_rad],
                color,
            );
        });
    }

    /// Draw an oriented wireframe 2D rectangle centered at `center`.
    pub fn rect(&mut self, center: Vec2, size: Vec2, angle_rad: f32, color: Color) {
        self.emit_target(|ctx| draw_2d_primitive::rect(ctx, center, size, angle_rad, false, color));
    }

    /// Draw an oriented filled 2D rectangle centered at `center`.
    pub fn rect_filled(&mut self, center: Vec2, size: Vec2, angle_rad: f32, color: Color) {
        self.emit_target(|ctx| draw_2d_primitive::rect(ctx, center, size, angle_rad, true, color));
    }

    /// Draw an axis-aligned 2D bounding box.
    pub fn aabb(&mut self, bounds: Aabb2D, color: Color) {
        if bounds.is_empty() {
            return;
        }
        self.rect(bounds.center(), bounds.size(), 0.0, color);
    }

    /// Draw a wireframe 2D capsule centered at `center`.
    pub fn capsule(&mut self, center: Vec2, radius: f32, half_height: f32, angle_rad: f32, color: Color) {
        self.emit_target(|ctx| tessellate::push_capsule_2d(ctx, center, radius, half_height, angle_rad, color));
    }

    /// Draw a closed 2D polygon outline.
    pub fn polygon(&mut self, points: &[Vec2], color: Color) {
        self.emit_target(|ctx| draw_2d_primitive::polygon(ctx, points, false, color));
    }

    /// Draw a filled convex/fan 2D polygon.
    pub fn polygon_filled(&mut self, points: &[Vec2], color: Color) {
        self.emit_target(|ctx| draw_2d_primitive::polygon(ctx, points, true, color));
    }

    /// Draw a 2D arrow with chevron head from `start` to `end`.
    pub fn arrow(&mut self, start: Vec2, end: Vec2, head_size: f32, color: Color) {
        self.emit_target(|ctx| tessellate::push_arrow(ctx, start.extend(0.0), end.extend(0.0), head_size, color));
    }

    /// Draw a 2D cross hair centered at `center`.
    pub fn cross(&mut self, center: Vec2, size: f32, color: Color) {
        self.emit_target(|ctx| draw_2d_primitive::cross(ctx, center, size, color));
    }

    /// Draw a screen-sized billboarded 2D marker glyph at `position`.
    pub fn marker(&mut self, position: Vec2, size_px: f32, shape: GizmoMarkerShape, color: Color) {
        self.emit_target(|ctx| tessellate::push_marker(ctx, position.extend(0.0), size_px, shape, color));
    }

    /// Draw a 2D regular grid centered at `center`.
    pub fn grid(&mut self, center: Vec2, cell_size: Vec2, cells: [u32; 2], color: Color) {
        self.emit_target(|ctx| {
            tessellate::push_grid(ctx, center.extend(0.0), [Vec3::X, Vec3::Y], cell_size, cells, color);
        });
    }

    /// Draw a cubic Bezier curve sampled in `segments` steps.
    pub fn bezier(&mut self, p0: Vec2, p1: Vec2, p2: Vec2, p3: Vec2, segments: u32, color: Color) {
        let ctrl = [p0.extend(0.0), p1.extend(0.0), p2.extend(0.0), p3.extend(0.0)];
        self.emit_target(|ctx| tessellate::push_bezier(ctx, ctrl, segments, color));
    }

    /// Draw red/green XY local axes arrows anchored at `pose`.
    pub fn axes(&mut self, pose: NodePose2D, size: f32) {
        self.emit_target(|ctx| draw_2d_primitive::axes(ctx, pose.position, pose.rotation, size));
    }

    /// Record a deferred world-space 2D icon billboard.
    pub fn icon(&mut self, position: Vec2, asset_id: AssetId, size_px: f32, tint: Color) {
        self.emit_target(|ctx| tessellate::push_icon(ctx, position.extend(0.0), asset_id, size_px, tint));
    }

    /// Record a deferred world-space 2D label at the default 12px font size.
    pub fn label(&mut self, position: Vec2, text: impl Into<String>, color: Color) {
        self.label_sized(position, text, 12.0, color);
    }

    /// Record a deferred world-space 2D label with an explicit pixel font size.
    pub fn label_sized(&mut self, position: Vec2, text: impl Into<String>, font_size_px: f32, color: Color) {
        let text = text.into();
        let font_size_px = font_size_px.max(1.0);
        self.emit_target(|ctx| tessellate::push_label(ctx, position.extend(0.0), text, color, font_size_px));
    }

    /// Stamp a retained [`GizmoAsset2D`] at `pose` using the current style group, tint, and matrix.
    pub fn asset(&mut self, pose: NodePose2D, asset: &GizmoAsset2D) {
        if asset.is_empty() {
            return;
        }
        let pose_mat = affine2_to_mat4(pose.to_affine());
        self.recorder.emit(|batch, style, mat, _| {
            batch.extend_filtered(
                &asset.batch,
                &GizmoBatchTransform {
                    matrix: mat * pose_mat,
                    tint: Some(style.color),
                    layer_override: Some(style.layer_mask),
                    is_2d_override: Some(true),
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

impl Resource for Gizmos2D {}

pub(crate) mod draw_2d_primitive {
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
