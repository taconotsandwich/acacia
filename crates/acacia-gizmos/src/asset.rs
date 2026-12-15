use acacia_core::{AssetId, Color, NodePose3D};
use acacia_ecs::Component;
use glam::{Affine2, Mat4, Vec2, Vec3};
use serde::{Deserialize, Serialize};

use crate::gizmos2d::draw_2d_primitive;
use crate::gizmos3d::draw_3d_primitive;
use crate::stream::GizmoPrimitiveBatch;
use crate::style::{GizmoGroup, GizmoMarkerShape, GizmoStyle};
use crate::tessellate::{self, TessellateTarget};

/// Retained, pre-tessellated 2D gizmo geometry that can be attached or stamped cleanly.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GizmoAsset2D {
    pub batch: GizmoPrimitiveBatch,
    pub style: GizmoStyle,
}

impl GizmoAsset2D {
    /// Create an empty retained 2D gizmo asset with default styling.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Replace current builder style used for subsequent draws on this asset.
    pub fn set_style(&mut self, style: GizmoStyle) {
        self.style = style;
    }

    /// Clear all recorded primitives.
    pub fn clear(&mut self) {
        self.batch.clear();
    }

    /// Returns `true` when the asset holds no primitives.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.batch.is_empty()
    }

    fn target(&mut self) -> TessellateTarget<'_> {
        TessellateTarget {
            batch: &mut self.batch,
            style: self.style,
            matrix: Mat4::IDENTITY,
            is_2d: true,
        }
    }

    /// Record a 2D line segment into this retained asset.
    pub fn line(&mut self, a: Vec2, b: Vec2, color: Color) {
        let mut ctx = self.target();
        draw_2d_primitive::polyline(&mut ctx, &[a, b], false, color);
    }

    /// Record a 2D wireframe circle into this retained asset.
    pub fn circle(&mut self, center: Vec2, radius: f32, color: Color) {
        let mut ctx = self.target();
        draw_2d_primitive::circle(&mut ctx, center, radius, false, color);
    }

    /// Record a 2D wireframe rectangle into this retained asset.
    pub fn rect(&mut self, center: Vec2, size: Vec2, angle_rad: f32, color: Color) {
        let mut ctx = self.target();
        draw_2d_primitive::rect(&mut ctx, center, size, angle_rad, false, color);
    }
}

/// Retained, pre-tessellated 3D gizmo geometry that can be attached or stamped cleanly.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct GizmoAsset3D {
    pub batch: GizmoPrimitiveBatch,
    pub style: GizmoStyle,
}

impl GizmoAsset3D {
    /// Create an empty retained 3D gizmo asset with default styling.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Replace current builder style used for subsequent draws on this asset.
    pub fn set_style(&mut self, style: GizmoStyle) {
        self.style = style;
    }

    /// Clear all recorded primitives.
    pub fn clear(&mut self) {
        self.batch.clear();
    }

    /// Returns `true` when the asset holds no primitives.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.batch.is_empty()
    }

    fn target(&mut self) -> TessellateTarget<'_> {
        TessellateTarget {
            batch: &mut self.batch,
            style: self.style,
            matrix: Mat4::IDENTITY,
            is_2d: false,
        }
    }

    /// Record a 3D line segment into this retained asset.
    pub fn line(&mut self, a: Vec3, b: Vec3, color: Color) {
        let mut ctx = self.target();
        draw_3d_primitive::polyline(&mut ctx, &[a, b], false, color);
    }

    /// Record a 3D wireframe box centered at `center` into this retained asset.
    pub fn wire_box(&mut self, center: Vec3, size: Vec3, color: Color) {
        let mut ctx = self.target();
        tessellate::push_box_3d(&mut ctx, center, glam::Quat::IDENTITY, size, false, color);
    }

    /// Record an oriented filled 3D box at `pose` with full `size` into this retained asset.
    pub fn box_filled(&mut self, pose: NodePose3D, size: Vec3, color: Color) {
        let mut ctx = self.target();
        tessellate::push_box_3d(&mut ctx, pose.position, pose.rotation, size * pose.scale, true, color);
    }

    /// Record a 3D wireframe sphere into this retained asset.
    pub fn wire_sphere(&mut self, center: Vec3, radius: f32, color: Color) {
        let mut ctx = self.target();
        tessellate::push_sphere_3d(&mut ctx, center, radius, false, color);
    }

    /// Record a 3D filled sphere into this retained asset.
    pub fn sphere_filled(&mut self, center: Vec3, radius: f32, color: Color) {
        let mut ctx = self.target();
        tessellate::push_sphere_3d(&mut ctx, center, radius, true, color);
    }

    /// Record a 3D wireframe circle in the plane perpendicular to `normal` into this retained asset.
    pub fn circle(&mut self, center: Vec3, normal: Vec3, radius: f32, color: Color) {
        let mut ctx = self.target();
        draw_3d_primitive::circle(&mut ctx, center, normal, radius, false, color);
    }

    /// Record a 3D filled disc in the plane perpendicular to `normal` into this retained asset.
    pub fn circle_filled(&mut self, center: Vec3, normal: Vec3, radius: f32, color: Color) {
        let mut ctx = self.target();
        draw_3d_primitive::circle(&mut ctx, center, normal, radius, true, color);
    }

    /// Record a 3D arrow with pyramidal prongs from `start` to `end` into this retained asset.
    pub fn arrow(&mut self, start: Vec3, end: Vec3, head_size: f32, color: Color) {
        let mut ctx = self.target();
        tessellate::push_arrow(&mut ctx, start, end, head_size, color);
    }

    /// Record a 3D axis cross hair centered at `center` into this retained asset.
    pub fn cross(&mut self, center: Vec3, size: f32, color: Color) {
        let mut ctx = self.target();
        draw_3d_primitive::cross(&mut ctx, center, size, color);
    }

    /// Record a screen-sized billboarded 3D marker glyph at `position` into this retained asset.
    pub fn marker(&mut self, position: Vec3, size_px: f32, shape: GizmoMarkerShape, color: Color) {
        let mut ctx = self.target();
        tessellate::push_marker(&mut ctx, position, size_px, shape, color);
    }

    /// Record a deferred world-space 3D icon billboard into this retained asset.
    pub fn icon(&mut self, position: Vec3, asset_id: AssetId, size_px: f32, tint: Color) {
        let mut ctx = self.target();
        tessellate::push_icon(&mut ctx, position, asset_id, size_px, tint);
    }

    /// Record a deferred world-space 3D label at the default 12px font size into this retained asset.
    pub fn label(&mut self, position: Vec3, text: impl Into<String>, color: Color) {
        let mut ctx = self.target();
        tessellate::push_label(&mut ctx, position, text.into(), color, 12.0);
    }
}

/// Component rendering a retained [`GizmoAsset2D`] anchored at the entity's transform.
#[derive(Clone, Debug, PartialEq, Component, Serialize, Deserialize)]
pub struct GizmoRenderer2D {
    pub asset: GizmoAsset2D,
    pub tint: Color,
    pub enabled: bool,
    pub group: GizmoGroup,
    pub layer_mask: u32,
}

impl Default for GizmoRenderer2D {
    fn default() -> Self {
        Self {
            asset: GizmoAsset2D::default(),
            tint: Color::WHITE,
            enabled: true,
            group: GizmoGroup::GENERAL,
            layer_mask: u32::MAX,
        }
    }
}

/// Component rendering a retained [`GizmoAsset3D`] anchored at the entity's transform.
#[derive(Clone, Debug, PartialEq, Component, Serialize, Deserialize)]
pub struct GizmoRenderer3D {
    pub asset: GizmoAsset3D,
    pub tint: Color,
    pub enabled: bool,
    pub group: GizmoGroup,
    pub layer_mask: u32,
}

impl Default for GizmoRenderer3D {
    fn default() -> Self {
        Self {
            asset: GizmoAsset3D::default(),
            tint: Color::WHITE,
            enabled: true,
            group: GizmoGroup::GENERAL,
            layer_mask: u32::MAX,
        }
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
