use acacia_core::{Aabb2D, AssetId, Color};
use acacia_ecs::Component;
use acacia_loader::Handle;
use glam::Vec2;

use super::{ShapeMeshSettings, ShapePoint, ShapePointError, ShapeProfile, ShapeTangentMode, outline};

#[derive(Debug, Clone, Component, acacia_node::NodeComponent)]
#[node_component(
    key = "acacia.terrain.Terrain2D",
    icon = acacia_node::EditorIcons::MAP,
    category = Rendering,
    dimension = Requires2D
)]
#[component(enableable)]
pub struct Terrain2D {
    #[node_component(rename = "Profile")]
    pub profile: Handle<ShapeProfile>,
    #[node_component(rename = "IsOpenEnded")]
    pub is_open_ended: bool,
    #[node_component(rename = "SplineDetail", default = 16)]
    pub spline_detail: u32,
    #[node_component(rename = "CornerAngleThreshold", default = 30.0)]
    pub corner_angle_threshold: f32,
    #[node_component(rename = "FillPixelsPerUnit", default = 100.0)]
    pub fill_pixels_per_unit: f32,
    #[node_component(rename = "WorldSpaceUV")]
    pub world_space_uv: bool,
    #[node_component(rename = "StretchUV")]
    pub stretch_uv: bool,
    #[node_component(rename = "Color", group = super::descriptor::ColorKeys)]
    pub color: Color,
    #[node_component(rename = "SortLayer")]
    pub sort_layer: u8,
    #[node_component(rename = "SortOrder")]
    pub sort_order: i16,
    #[node_component(rename = "UpdateCollider", default = true)]
    pub update_collider: bool,
    #[node_component(rename = "ColliderDetail", default = 8)]
    pub collider_detail: u32,
    #[node_component(rename = "ColliderOffset")]
    pub collider_offset: f32,
    #[node_component(rename = "Points", group = super::descriptor::PointValues)]
    points: Vec<ShapePoint>,
    #[node_component(skip)]
    revision: u64,
    #[node_component(skip)]
    pub(super) bounds: Aabb2D,
}

impl Default for Terrain2D {
    fn default() -> Self {
        Self {
            profile: Handle::new(AssetId::NIL),
            is_open_ended: false,
            spline_detail: 16,
            corner_angle_threshold: 30.0,
            fill_pixels_per_unit: 100.0,
            world_space_uv: false,
            stretch_uv: false,
            color: Color::WHITE,
            sort_layer: 0,
            sort_order: 0,
            update_collider: true,
            collider_detail: 8,
            collider_offset: 0.0,
            points: Vec::new(),
            revision: 0,
            bounds: Aabb2D::ZERO,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum TerrainError {
    #[error(transparent)]
    Point(#[from] ShapePointError),
    #[error("shape point index is out of range")]
    PointIndex,
    #[error("shape detail must be in 1..=64")]
    Detail,
    #[error("corner angle threshold must be finite and in 0..=180")]
    CornerAngle,
    #[error("fill pixels per unit must be finite and positive")]
    FillPixelsPerUnit,
    #[error("shape tint and collider offset must be finite")]
    NonFinite,
}

impl Terrain2D {
    pub fn get_points(&self) -> &[ShapePoint] {
        &self.points
    }

    pub fn point(&self, index: usize) -> Option<ShapePoint> {
        self.points.get(index).copied()
    }

    pub fn set_points(&mut self, points: &[ShapePoint]) -> Result<(), TerrainError> {
        for point in points {
            point.validate()?;
        }
        if self.points != points {
            self.points = points.to_vec();
            self.revision = self.revision.wrapping_add(1);
        }
        Ok(())
    }

    pub fn set_point(&mut self, index: usize, mut point: ShapePoint) -> Result<(), TerrainError> {
        point.validate()?;
        let previous = self.point(index).ok_or(TerrainError::PointIndex)?;
        if point.mode == ShapeTangentMode::Continuous {
            if point.right_tangent != previous.right_tangent && point.left_tangent == previous.left_tangent {
                point.left_tangent = -point.right_tangent.normalize_or_zero() * point.left_tangent.length();
            } else if point.left_tangent != previous.left_tangent && point.right_tangent == previous.right_tangent {
                point.right_tangent = -point.left_tangent.normalize_or_zero() * point.right_tangent.length();
            }
        }
        point.validate()?;
        if previous != point {
            self.points[index] = point;
            self.revision = self.revision.wrapping_add(1);
        }
        Ok(())
    }

    pub fn insert_point(&mut self, index: usize, point: ShapePoint) -> Result<(), TerrainError> {
        point.validate()?;
        if index > self.points.len() {
            return Err(TerrainError::PointIndex);
        }
        self.points.insert(index, point);
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }

    pub fn remove_point(&mut self, index: usize) -> Result<(), TerrainError> {
        if index >= self.points.len() {
            return Err(TerrainError::PointIndex);
        }
        self.points.remove(index);
        self.revision = self.revision.wrapping_add(1);
        Ok(())
    }

    pub fn get_outline(&self, results: &mut Vec<Vec2>) {
        outline::compute(&self.points, self.is_open_ended, self.spline_detail, results);
    }

    pub fn local_bounds(&self) -> Aabb2D {
        self.bounds
    }

    pub(super) fn revision(&self) -> u64 {
        self.revision
    }

    #[doc(hidden)]
    pub fn validate(&self) -> Result<(), TerrainError> {
        if !(1..=64).contains(&self.spline_detail) || !(1..=64).contains(&self.collider_detail) {
            return Err(TerrainError::Detail);
        }
        if !(0.0..=180.0).contains(&self.corner_angle_threshold) {
            return Err(TerrainError::CornerAngle);
        }
        if !self.fill_pixels_per_unit.is_finite() || self.fill_pixels_per_unit <= 0.0 {
            return Err(TerrainError::FillPixelsPerUnit);
        }
        if !self.collider_offset.is_finite()
            || [self.color.r, self.color.g, self.color.b, self.color.a]
                .into_iter()
                .any(|value| !value.is_finite())
        {
            return Err(TerrainError::NonFinite);
        }
        for point in &self.points {
            point.validate()?;
        }
        Ok(())
    }

    pub(super) fn mesh_settings(&self) -> ShapeMeshSettings {
        ShapeMeshSettings {
            open_ended: self.is_open_ended,
            spline_detail: self.spline_detail,
            corner_angle_threshold: self.corner_angle_threshold,
            fill_pixels_per_unit: self.fill_pixels_per_unit,
            stretch_uv: self.stretch_uv,
        }
    }
}
