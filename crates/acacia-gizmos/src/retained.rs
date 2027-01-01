use acacia_app::RenderLayerMask;
use acacia_core::engine::{ToGlam, glam_slice};
use acacia_core::{Color, NodePose2D, NodePose3D, TextureRef, Vector2, Vector3};
use acacia_ecs::Component;
use glam::{Affine2, Mat4};

use crate::gizmos2d::{GizmoScope2D, draw2d_primitive};
use crate::gizmos3d::{GizmoScope3D, draw3d_primitive};
use crate::recorder::{
    GizmoScopeTarget2D, GizmoScopeTarget3D, RetainedScopeRestore, style_with_color, style_with_line_width,
};
use crate::stream::GizmoPrimitiveBatch;
use crate::style::{GizmoGroup, GizmoMarkerShape, GizmoStyle};
use crate::tessellate::{self, TessellateTarget};

/// Retained, pre-tessellated 2D gizmo geometry that can be attached or stamped cleanly.
#[derive(Clone, Debug, PartialEq)]
pub struct RetainedGizmo2D {
    pub(crate) batch: GizmoPrimitiveBatch,
    pub(crate) style: GizmoStyle,
    matrix: Mat4,
}

impl Default for RetainedGizmo2D {
    fn default() -> Self {
        Self {
            batch: GizmoPrimitiveBatch::default(),
            style: GizmoStyle::default(),
            matrix: Mat4::IDENTITY,
        }
    }
}

impl GizmoScopeTarget2D for RetainedGizmo2D {
    type Restore = RetainedScopeRestore;

    fn push_style_scope(&mut self, style: GizmoStyle) -> Self::Restore {
        let previous = self.style;
        self.style = style;
        RetainedScopeRestore::Style(previous)
    }

    fn push_matrix_scope(&mut self, matrix: Mat4) -> Self::Restore {
        let previous = self.matrix;
        self.matrix = previous * matrix;
        RetainedScopeRestore::Matrix(previous)
    }

    fn restore_scope(&mut self, restore: Self::Restore) {
        match restore {
            RetainedScopeRestore::Style(previous) => self.style = previous,
            RetainedScopeRestore::Matrix(previous) => self.matrix = previous,
        }
    }
}

impl RetainedGizmo2D {
    /// Create an empty retained 2D gizmo with default styling.
    #[must_use]
    #[cfg(test)]
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Push `style` onto this gizmo and restore the previous style when the guard drops.
    pub fn with_style(&mut self, style: GizmoStyle) -> GizmoScope2D<'_, Self> {
        GizmoScope2D::style(self, style)
    }

    /// Push a style override with `color` tint (`Color::WHITE` leaves explicit colors unchanged).
    pub fn with_color(&mut self, color: Color) -> GizmoScope2D<'_, Self> {
        let style = style_with_color(self.style, color);
        GizmoScope2D::style(self, style)
    }

    /// Push a style override with stroke width in logical pixels.
    pub fn with_line_width(&mut self, line_width_px: f32) -> GizmoScope2D<'_, Self> {
        let style = style_with_line_width(self.style, line_width_px);
        GizmoScope2D::style(self, style)
    }

    /// Push `pose` onto this gizmo's transform stack and restore it when the guard drops.
    pub fn with_pose(&mut self, pose: NodePose2D) -> GizmoScope2D<'_, Self> {
        GizmoScope2D::matrix(self, affine2_to_mat4(pose.to_matrix().to_glam()))
    }

    /// Clear all recorded primitives.
    pub fn clear(&mut self) {
        self.batch.clear();
    }

    /// Returns `true` when the gizmo holds no primitives.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.batch.is_empty()
    }

    fn target(&mut self) -> TessellateTarget<'_> {
        TessellateTarget {
            batch: &mut self.batch,
            style: self.style,
            matrix: self.matrix,
            is_2d: true,
        }
    }

    /// Record a 2D line segment into this retained gizmo.
    pub fn line(&mut self, a: Vector2, b: Vector2, color: Color) {
        let mut ctx = self.target();
        draw2d_primitive::polyline(&mut ctx, &[a.to_glam(), b.to_glam()], false, color);
    }

    /// Record a 2D ray from `origin` along `dir` into this retained gizmo.
    pub fn ray(&mut self, origin: Vector2, dir: Vector2, color: Color) {
        let mut ctx = self.target();
        draw2d_primitive::polyline(&mut ctx, &[origin.to_glam(), (origin + dir).to_glam()], false, color);
    }

    /// Record a 2D open or closed polyline through `points` into this retained gizmo.
    pub fn polyline(&mut self, points: &[Vector2], closed: bool, color: Color) {
        let mut ctx = self.target();
        draw2d_primitive::polyline(&mut ctx, glam_slice(points), closed, color);
    }

    /// Record a 2D wireframe circle into this retained gizmo.
    pub fn circle(&mut self, center: Vector2, radius: f32, color: Color) {
        let mut ctx = self.target();
        draw2d_primitive::circle(&mut ctx, center.to_glam(), radius, false, color);
    }

    /// Record a 2D filled circle into this retained gizmo.
    pub fn circle_filled(&mut self, center: Vector2, radius: f32, color: Color) {
        let mut ctx = self.target();
        draw2d_primitive::circle(&mut ctx, center.to_glam(), radius, true, color);
    }

    /// Record a 2D wireframe rectangle into this retained gizmo.
    pub fn rect(&mut self, center: Vector2, size: Vector2, angle_rad: f32, color: Color) {
        let mut ctx = self.target();
        draw2d_primitive::rect(&mut ctx, center.to_glam(), size.to_glam(), angle_rad, false, color);
    }

    /// Record a 2D filled rectangle into this retained gizmo.
    pub fn rect_filled(&mut self, center: Vector2, size: Vector2, angle_rad: f32, color: Color) {
        let mut ctx = self.target();
        draw2d_primitive::rect(&mut ctx, center.to_glam(), size.to_glam(), angle_rad, true, color);
    }

    /// Record a closed 2D polygon outline into this retained gizmo.
    pub fn polygon(&mut self, points: &[Vector2], color: Color) {
        let mut ctx = self.target();
        draw2d_primitive::polygon(&mut ctx, glam_slice(points), false, color);
    }

    /// Record a filled convex/fan 2D polygon into this retained gizmo.
    pub fn polygon_filled(&mut self, points: &[Vector2], color: Color) {
        let mut ctx = self.target();
        draw2d_primitive::polygon(&mut ctx, glam_slice(points), true, color);
    }

    /// Record a 2D arrow with chevron head from `start` to `end` into this retained gizmo.
    pub fn arrow(&mut self, start: Vector2, end: Vector2, head_size: f32, color: Color) {
        let mut ctx = self.target();
        tessellate::push_arrow(
            &mut ctx,
            start.to_glam().extend(0.0),
            end.to_glam().extend(0.0),
            head_size,
            color,
        );
    }

    /// Record a 2D cross hair centered at `center` into this retained gizmo.
    pub fn cross(&mut self, center: Vector2, size: f32, color: Color) {
        let mut ctx = self.target();
        draw2d_primitive::cross(&mut ctx, center.to_glam(), size, color);
    }

    /// Record a screen-sized billboarded 2D marker glyph at `position` into this retained gizmo.
    pub fn marker(&mut self, position: Vector2, size_px: f32, shape: GizmoMarkerShape, color: Color) {
        let mut ctx = self.target();
        tessellate::push_marker(&mut ctx, position.to_glam().extend(0.0), size_px, shape, color);
    }

    /// Record a deferred world-space 2D icon billboard of `texture` into this retained gizmo; a nil
    /// texture records nothing.
    pub fn icon(&mut self, position: Vector2, texture: TextureRef, size_px: f32, tint: Color) {
        let mut ctx = self.target();
        tessellate::push_icon(&mut ctx, position.to_glam().extend(0.0), texture, size_px, tint);
    }

    /// Record a deferred world-space 2D label with an explicit pixel font size into this retained gizmo.
    pub fn label(&mut self, position: Vector2, text: impl Into<String>, color: Color, font_size_px: f32) {
        let mut ctx = self.target();
        tessellate::push_label(
            &mut ctx,
            position.to_glam().extend(0.0),
            text.into(),
            color,
            font_size_px.max(1.0),
        );
    }
}

/// Retained, pre-tessellated 3D gizmo geometry that can be attached or stamped cleanly.
#[derive(Clone, Debug, PartialEq)]
pub struct RetainedGizmo3D {
    pub(crate) batch: GizmoPrimitiveBatch,
    pub(crate) style: GizmoStyle,
    matrix: Mat4,
}

impl Default for RetainedGizmo3D {
    fn default() -> Self {
        Self {
            batch: GizmoPrimitiveBatch::default(),
            style: GizmoStyle::default(),
            matrix: Mat4::IDENTITY,
        }
    }
}

impl GizmoScopeTarget3D for RetainedGizmo3D {
    type Restore = RetainedScopeRestore;

    fn push_style_scope(&mut self, style: GizmoStyle) -> Self::Restore {
        let previous = self.style;
        self.style = style;
        RetainedScopeRestore::Style(previous)
    }

    fn push_matrix_scope(&mut self, matrix: Mat4) -> Self::Restore {
        let previous = self.matrix;
        self.matrix = previous * matrix;
        RetainedScopeRestore::Matrix(previous)
    }

    fn restore_scope(&mut self, restore: Self::Restore) {
        match restore {
            RetainedScopeRestore::Style(previous) => self.style = previous,
            RetainedScopeRestore::Matrix(previous) => self.matrix = previous,
        }
    }
}

impl RetainedGizmo3D {
    /// Create an empty retained 3D gizmo with default styling.
    #[must_use]
    #[cfg(test)]
    pub(crate) fn new() -> Self {
        Self::default()
    }

    /// Push `style` onto this gizmo and restore the previous style when the guard drops.
    pub fn with_style(&mut self, style: GizmoStyle) -> GizmoScope3D<'_, Self> {
        GizmoScope3D::style(self, style)
    }

    /// Push a style override with `color` tint (`Color::WHITE` leaves explicit colors unchanged).
    pub fn with_color(&mut self, color: Color) -> GizmoScope3D<'_, Self> {
        let style = style_with_color(self.style, color);
        GizmoScope3D::style(self, style)
    }

    /// Push a style override with stroke width in logical pixels.
    pub fn with_line_width(&mut self, line_width_px: f32) -> GizmoScope3D<'_, Self> {
        let style = style_with_line_width(self.style, line_width_px);
        GizmoScope3D::style(self, style)
    }

    /// Push `pose` onto this gizmo's transform stack and restore it when the guard drops.
    pub fn with_pose(&mut self, pose: NodePose3D) -> GizmoScope3D<'_, Self> {
        GizmoScope3D::matrix(self, pose.to_matrix().to_glam())
    }

    /// Clear all recorded primitives.
    pub fn clear(&mut self) {
        self.batch.clear();
    }

    /// Returns `true` when the gizmo holds no primitives.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.batch.is_empty()
    }

    fn target(&mut self) -> TessellateTarget<'_> {
        TessellateTarget {
            batch: &mut self.batch,
            style: self.style,
            matrix: self.matrix,
            is_2d: false,
        }
    }

    /// Record a 3D line segment into this retained gizmo.
    pub fn line(&mut self, a: Vector3, b: Vector3, color: Color) {
        let mut ctx = self.target();
        draw3d_primitive::polyline(&mut ctx, &[a.to_glam(), b.to_glam()], false, color);
    }

    /// Record a 3D ray from `origin` along `dir` into this retained gizmo.
    pub fn ray(&mut self, origin: Vector3, dir: Vector3, color: Color) {
        let mut ctx = self.target();
        draw3d_primitive::polyline(&mut ctx, &[origin.to_glam(), (origin + dir).to_glam()], false, color);
    }

    /// Record a 3D open or closed polyline through `points` into this retained gizmo.
    pub fn polyline(&mut self, points: &[Vector3], closed: bool, color: Color) {
        let mut ctx = self.target();
        draw3d_primitive::polyline(&mut ctx, glam_slice(points), closed, color);
    }

    /// Record an oriented wireframe 3D box at `pose` with full `size` into this retained gizmo.
    pub fn wire_box(&mut self, pose: NodePose3D, size: Vector3, color: Color) {
        let mut ctx = self.target();
        tessellate::push_box_3d(
            &mut ctx,
            pose.position.to_glam(),
            pose.rotation.to_glam(),
            size.to_glam() * pose.scale.to_glam(),
            false,
            color,
        );
    }

    /// Record an oriented filled 3D box at `pose` with full `size` into this retained gizmo.
    pub fn box_filled(&mut self, pose: NodePose3D, size: Vector3, color: Color) {
        let mut ctx = self.target();
        tessellate::push_box_3d(
            &mut ctx,
            pose.position.to_glam(),
            pose.rotation.to_glam(),
            size.to_glam() * pose.scale.to_glam(),
            true,
            color,
        );
    }

    /// Record a 3D wireframe sphere into this retained gizmo.
    pub fn wire_sphere(&mut self, center: Vector3, radius: f32, color: Color) {
        let mut ctx = self.target();
        tessellate::push_sphere_3d(&mut ctx, center.to_glam(), radius, false, color);
    }

    /// Record a 3D filled sphere into this retained gizmo.
    pub fn sphere_filled(&mut self, center: Vector3, radius: f32, color: Color) {
        let mut ctx = self.target();
        tessellate::push_sphere_3d(&mut ctx, center.to_glam(), radius, true, color);
    }

    /// Record a 3D wireframe circle in the plane perpendicular to `normal` into this retained gizmo.
    pub fn circle(&mut self, center: Vector3, normal: Vector3, radius: f32, color: Color) {
        let mut ctx = self.target();
        draw3d_primitive::circle(&mut ctx, center.to_glam(), normal.to_glam(), radius, false, color);
    }

    /// Record a 3D filled disc in the plane perpendicular to `normal` into this retained gizmo.
    pub fn circle_filled(&mut self, center: Vector3, normal: Vector3, radius: f32, color: Color) {
        let mut ctx = self.target();
        draw3d_primitive::circle(&mut ctx, center.to_glam(), normal.to_glam(), radius, true, color);
    }

    /// Record a 3D arrow with pyramidal prongs from `start` to `end` into this retained gizmo.
    pub fn arrow(&mut self, start: Vector3, end: Vector3, head_size: f32, color: Color) {
        let mut ctx = self.target();
        tessellate::push_arrow(&mut ctx, start.to_glam(), end.to_glam(), head_size, color);
    }

    /// Record a 3D axis cross hair centered at `center` into this retained gizmo.
    pub fn cross(&mut self, center: Vector3, size: f32, color: Color) {
        let mut ctx = self.target();
        draw3d_primitive::cross(&mut ctx, center.to_glam(), size, color);
    }

    /// Record a screen-sized billboarded 3D marker glyph at `position` into this retained gizmo.
    pub fn marker(&mut self, position: Vector3, size_px: f32, shape: GizmoMarkerShape, color: Color) {
        let mut ctx = self.target();
        tessellate::push_marker(&mut ctx, position.to_glam(), size_px, shape, color);
    }

    /// Record a deferred world-space 3D icon billboard of `texture` into this retained gizmo; a nil
    /// texture records nothing.
    pub fn icon(&mut self, position: Vector3, texture: TextureRef, size_px: f32, tint: Color) {
        let mut ctx = self.target();
        tessellate::push_icon(&mut ctx, position.to_glam(), texture, size_px, tint);
    }

    /// Record a deferred world-space 3D label with an explicit pixel font size into this retained gizmo.
    pub fn label(&mut self, position: Vector3, text: impl Into<String>, color: Color, font_size_px: f32) {
        let mut ctx = self.target();
        tessellate::push_label(&mut ctx, position.to_glam(), text.into(), color, font_size_px.max(1.0));
    }
}

/// Component rendering a [`RetainedGizmo2D`] anchored at the entity's transform.
#[derive(Clone, Debug, PartialEq, Component)]
pub struct GizmoRenderer2D {
    pub(crate) gizmo: RetainedGizmo2D,
    pub(crate) tint: Color,
    pub(crate) enabled: bool,
    pub(crate) group: GizmoGroup,
    pub(crate) layer_mask: RenderLayerMask,
}

impl Default for GizmoRenderer2D {
    fn default() -> Self {
        Self {
            gizmo: RetainedGizmo2D::default(),
            tint: Color::WHITE,
            enabled: true,
            group: GizmoGroup::GENERAL,
            layer_mask: RenderLayerMask::ALL,
        }
    }
}

impl GizmoRenderer2D {
    pub fn gizmo(&self) -> &RetainedGizmo2D {
        &self.gizmo
    }

    pub fn gizmo_mut(&mut self) -> &mut RetainedGizmo2D {
        &mut self.gizmo
    }

    pub fn set_gizmo(&mut self, gizmo: RetainedGizmo2D) {
        self.gizmo = gizmo;
    }

    #[must_use]
    pub fn with_gizmo(mut self, gizmo: RetainedGizmo2D) -> Self {
        self.gizmo = gizmo;
        self
    }

    pub fn tint(&self) -> Color {
        self.tint
    }

    pub fn set_tint(&mut self, tint: Color) {
        self.tint = tint;
    }

    #[must_use]
    pub fn with_tint(mut self, tint: Color) -> Self {
        self.tint = tint;
        self
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    #[must_use]
    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn group(&self) -> GizmoGroup {
        self.group
    }

    pub fn set_group(&mut self, group: GizmoGroup) {
        self.group = group;
    }

    #[must_use]
    pub fn with_group(mut self, group: GizmoGroup) -> Self {
        self.group = group;
        self
    }

    pub fn layer_mask(&self) -> RenderLayerMask {
        self.layer_mask
    }

    pub fn set_layer_mask(&mut self, layer_mask: RenderLayerMask) {
        self.layer_mask = layer_mask;
    }

    #[must_use]
    pub fn with_layer_mask(mut self, layer_mask: RenderLayerMask) -> Self {
        self.layer_mask = layer_mask;
        self
    }
}

/// Component rendering a [`RetainedGizmo3D`] anchored at the entity's transform.
#[derive(Clone, Debug, PartialEq, Component)]
pub struct GizmoRenderer3D {
    pub(crate) gizmo: RetainedGizmo3D,
    pub(crate) tint: Color,
    pub(crate) enabled: bool,
    pub(crate) group: GizmoGroup,
    pub(crate) layer_mask: RenderLayerMask,
}

impl Default for GizmoRenderer3D {
    fn default() -> Self {
        Self {
            gizmo: RetainedGizmo3D::default(),
            tint: Color::WHITE,
            enabled: true,
            group: GizmoGroup::GENERAL,
            layer_mask: RenderLayerMask::ALL,
        }
    }
}

impl GizmoRenderer3D {
    pub fn gizmo(&self) -> &RetainedGizmo3D {
        &self.gizmo
    }

    pub fn gizmo_mut(&mut self) -> &mut RetainedGizmo3D {
        &mut self.gizmo
    }

    pub fn set_gizmo(&mut self, gizmo: RetainedGizmo3D) {
        self.gizmo = gizmo;
    }

    #[must_use]
    pub fn with_gizmo(mut self, gizmo: RetainedGizmo3D) -> Self {
        self.gizmo = gizmo;
        self
    }

    pub fn tint(&self) -> Color {
        self.tint
    }

    pub fn set_tint(&mut self, tint: Color) {
        self.tint = tint;
    }

    #[must_use]
    pub fn with_tint(mut self, tint: Color) -> Self {
        self.tint = tint;
        self
    }

    pub fn enabled(&self) -> bool {
        self.enabled
    }

    pub fn set_enabled(&mut self, enabled: bool) {
        self.enabled = enabled;
    }

    #[must_use]
    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    pub fn group(&self) -> GizmoGroup {
        self.group
    }

    pub fn set_group(&mut self, group: GizmoGroup) {
        self.group = group;
    }

    #[must_use]
    pub fn with_group(mut self, group: GizmoGroup) -> Self {
        self.group = group;
        self
    }

    pub fn layer_mask(&self) -> RenderLayerMask {
        self.layer_mask
    }

    pub fn set_layer_mask(&mut self, layer_mask: RenderLayerMask) {
        self.layer_mask = layer_mask;
    }

    #[must_use]
    pub fn with_layer_mask(mut self, layer_mask: RenderLayerMask) -> Self {
        self.layer_mask = layer_mask;
        self
    }
}

/// Convert a 2D affine matrix (`Affine2`) into a 4x4 matrix on the XY plane.
#[must_use]
pub(crate) fn affine2_to_mat4(affine: Affine2) -> Mat4 {
    let m = affine.matrix2;
    let t = affine.translation;
    Mat4::from_cols(
        glam::Vec4::new(m.x_axis.x, m.x_axis.y, 0.0, 0.0),
        glam::Vec4::new(m.y_axis.x, m.y_axis.y, 0.0, 0.0),
        glam::Vec4::new(0.0, 0.0, 1.0, 0.0),
        glam::Vec4::new(t.x, t.y, 0.0, 1.0),
    )
}
