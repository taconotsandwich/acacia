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
    pub(crate) profile: Handle<ShapeProfile>,
    #[node_component(rename = "IsOpenEnded")]
    pub(crate) is_open_ended: bool,
    #[node_component(rename = "SplineDetail", default = 16)]
    pub(crate) spline_detail: u32,
    #[node_component(rename = "CornerAngleThreshold", default = 30.0)]
    pub(crate) corner_angle_threshold: f32,
    #[node_component(rename = "FillPixelsPerUnit", default = 100.0)]
    pub(crate) fill_pixels_per_unit: f32,
    #[node_component(rename = "WorldSpaceUV")]
    pub(crate) world_space_uv: bool,
    #[node_component(rename = "StretchUV")]
    pub(crate) stretch_uv: bool,
    #[node_component(rename = "Color", group = super::descriptor::ColorKeys)]
    pub(crate) color: Color,
    #[node_component(rename = "SortLayer")]
    pub(crate) sort_layer: u8,
    #[node_component(rename = "SortOrder")]
    pub(crate) sort_order: i16,
    #[node_component(rename = "UpdateCollider", default = true)]
    pub(crate) update_collider: bool,
    #[node_component(rename = "ColliderDetail", default = 8)]
    pub(crate) collider_detail: u32,
    #[node_component(rename = "ColliderOffset")]
    pub(crate) collider_offset: f32,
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
    pub fn profile(&self) -> &Handle<ShapeProfile> {
        &self.profile
    }

    pub fn set_profile(&mut self, profile: Handle<ShapeProfile>) {
        self.profile = profile;
    }

    pub fn with_profile(mut self, profile: Handle<ShapeProfile>) -> Self {
        self.profile = profile;
        self
    }

    pub fn is_open_ended(&self) -> bool {
        self.is_open_ended
    }

    pub fn set_is_open_ended(&mut self, is_open_ended: bool) {
        self.is_open_ended = is_open_ended;
    }

    pub fn with_is_open_ended(mut self, is_open_ended: bool) -> Self {
        self.is_open_ended = is_open_ended;
        self
    }

    pub fn spline_detail(&self) -> u32 {
        self.spline_detail
    }

    pub fn set_spline_detail(&mut self, spline_detail: u32) -> Result<(), TerrainError> {
        if !(1..=64).contains(&spline_detail) {
            return Err(TerrainError::Detail);
        }
        self.spline_detail = spline_detail;
        Ok(())
    }

    pub fn with_spline_detail(mut self, spline_detail: u32) -> Result<Self, TerrainError> {
        self.set_spline_detail(spline_detail)?;
        Ok(self)
    }

    pub fn corner_angle_threshold(&self) -> f32 {
        self.corner_angle_threshold
    }

    pub fn set_corner_angle_threshold(&mut self, corner_angle_threshold: f32) -> Result<(), TerrainError> {
        if !(0.0..=180.0).contains(&corner_angle_threshold) {
            return Err(TerrainError::CornerAngle);
        }
        self.corner_angle_threshold = corner_angle_threshold;
        Ok(())
    }

    pub fn with_corner_angle_threshold(mut self, corner_angle_threshold: f32) -> Result<Self, TerrainError> {
        self.set_corner_angle_threshold(corner_angle_threshold)?;
        Ok(self)
    }

    pub fn fill_pixels_per_unit(&self) -> f32 {
        self.fill_pixels_per_unit
    }

    pub fn set_fill_pixels_per_unit(&mut self, fill_pixels_per_unit: f32) -> Result<(), TerrainError> {
        if !fill_pixels_per_unit.is_finite() || fill_pixels_per_unit <= 0.0 {
            return Err(TerrainError::FillPixelsPerUnit);
        }
        self.fill_pixels_per_unit = fill_pixels_per_unit;
        Ok(())
    }

    pub fn with_fill_pixels_per_unit(mut self, fill_pixels_per_unit: f32) -> Result<Self, TerrainError> {
        self.set_fill_pixels_per_unit(fill_pixels_per_unit)?;
        Ok(self)
    }

    pub fn world_space_uv(&self) -> bool {
        self.world_space_uv
    }

    pub fn set_world_space_uv(&mut self, world_space_uv: bool) {
        self.world_space_uv = world_space_uv;
    }

    pub fn with_world_space_uv(mut self, world_space_uv: bool) -> Self {
        self.world_space_uv = world_space_uv;
        self
    }

    pub fn stretch_uv(&self) -> bool {
        self.stretch_uv
    }

    pub fn set_stretch_uv(&mut self, stretch_uv: bool) {
        self.stretch_uv = stretch_uv;
    }

    pub fn with_stretch_uv(mut self, stretch_uv: bool) -> Self {
        self.stretch_uv = stretch_uv;
        self
    }

    pub fn color(&self) -> Color {
        self.color
    }

    pub fn set_color(&mut self, color: Color) -> Result<(), TerrainError> {
        if [color.r, color.g, color.b, color.a]
            .into_iter()
            .any(|value| !value.is_finite())
        {
            return Err(TerrainError::NonFinite);
        }
        self.color = color;
        Ok(())
    }

    pub fn with_color(mut self, color: Color) -> Result<Self, TerrainError> {
        self.set_color(color)?;
        Ok(self)
    }

    pub fn sort_layer(&self) -> u8 {
        self.sort_layer
    }

    pub fn set_sort_layer(&mut self, sort_layer: u8) {
        self.sort_layer = sort_layer;
    }

    pub fn with_sort_layer(mut self, sort_layer: u8) -> Self {
        self.sort_layer = sort_layer;
        self
    }

    pub fn sort_order(&self) -> i16 {
        self.sort_order
    }

    pub fn set_sort_order(&mut self, sort_order: i16) {
        self.sort_order = sort_order;
    }

    pub fn with_sort_order(mut self, sort_order: i16) -> Self {
        self.sort_order = sort_order;
        self
    }

    pub fn update_collider(&self) -> bool {
        self.update_collider
    }

    pub fn set_update_collider(&mut self, update_collider: bool) {
        self.update_collider = update_collider;
    }

    pub fn with_update_collider(mut self, update_collider: bool) -> Self {
        self.update_collider = update_collider;
        self
    }

    pub fn collider_detail(&self) -> u32 {
        self.collider_detail
    }

    pub fn set_collider_detail(&mut self, collider_detail: u32) -> Result<(), TerrainError> {
        if !(1..=64).contains(&collider_detail) {
            return Err(TerrainError::Detail);
        }
        self.collider_detail = collider_detail;
        Ok(())
    }

    pub fn with_collider_detail(mut self, collider_detail: u32) -> Result<Self, TerrainError> {
        self.set_collider_detail(collider_detail)?;
        Ok(self)
    }

    pub fn collider_offset(&self) -> f32 {
        self.collider_offset
    }

    pub fn set_collider_offset(&mut self, collider_offset: f32) -> Result<(), TerrainError> {
        if !collider_offset.is_finite() {
            return Err(TerrainError::NonFinite);
        }
        self.collider_offset = collider_offset;
        Ok(())
    }

    pub fn with_collider_offset(mut self, collider_offset: f32) -> Result<Self, TerrainError> {
        self.set_collider_offset(collider_offset)?;
        Ok(self)
    }

    pub fn get_points(&self) -> &[ShapePoint] {
        &self.points
    }

    pub fn point(&self, index: usize) -> Option<ShapePoint> {
        self.points.get(index).copied()
    }

    pub fn set_points(&mut self, points: &[ShapePoint]) -> Result<(), TerrainError> {
        for point in points {
            point.validate_fields()?;
        }
        if self.points != points {
            self.points = points.to_vec();
            self.revision = self.revision.wrapping_add(1);
        }
        Ok(())
    }

    pub fn set_point(&mut self, index: usize, mut point: ShapePoint) -> Result<(), TerrainError> {
        point.validate_fields()?;
        let previous = self.point(index).ok_or(TerrainError::PointIndex)?;
        if point.mode == ShapeTangentMode::Continuous {
            if point.right_tangent != previous.right_tangent && point.left_tangent == previous.left_tangent {
                point.left_tangent = -point.right_tangent.normalize_or_zero() * point.left_tangent.length();
            } else if point.left_tangent != previous.left_tangent && point.right_tangent == previous.right_tangent {
                point.right_tangent = -point.left_tangent.normalize_or_zero() * point.right_tangent.length();
            }
        }
        point.validate_fields()?;
        if previous != point {
            self.points[index] = point;
            self.revision = self.revision.wrapping_add(1);
        }
        Ok(())
    }

    pub fn insert_point(&mut self, index: usize, point: ShapePoint) -> Result<(), TerrainError> {
        point.validate_fields()?;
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

    pub(crate) fn validate_fields(&self) -> Result<(), TerrainError> {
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
            point.validate_fields()?;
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
