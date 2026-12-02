use acacia_core::Color;
use acacia_ecs::Component;
use glam::{Affine2, Mat4, Vec2, Vec3};
use serde::{Deserialize, Serialize};

use crate::gizmos2d::draw_2d_primitive;
use crate::gizmos3d::draw_3d_primitive;
use crate::stream::GizmoPrimitiveBatch;
use crate::style::{GizmoGroup, GizmoStyle};
use crate::tessellate::TessellateTarget;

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
        crate::tessellate::push_box_3d(&mut ctx, center, glam::Quat::IDENTITY, size, false, color);
    }

    /// Record a 3D wireframe sphere into this retained asset.
    pub fn wire_sphere(&mut self, center: Vec3, radius: f32, color: Color) {
        let mut ctx = self.target();
        crate::tessellate::push_sphere_3d(&mut ctx, center, radius, false, color);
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
