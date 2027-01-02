use crate::engine::Terrain2DProfileHandle;
use acacia_app::{SortLayer, SortOrder};
use acacia_core::AssetRef;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{AssetId, Color, Rect, Vector2};
use acacia_ecs::Component;
use acacia_loader::Handle;
use acacia_spline::engine::spline_segment_at;
use acacia_spline::{Spline2D, SplineData, SplinePoint2D, SplineTangentMode};
use core::f32::consts::PI;

use super::point_style::ShapeSpline;
use super::{
    DEFAULT_CORNER_ANGLE_THRESHOLD, ShapeMeshSettings, ShapePointStyle, ShapeProfile, Terrain2DError, outline,
};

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
    #[node_component(rename = "SplineDetail", default = 16)]
    pub(crate) spline_detail: u32,
    #[node_component(rename = "CornerAngleThreshold", default = DEFAULT_CORNER_ANGLE_THRESHOLD)]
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
    pub(crate) sort_layer: SortLayer,
    #[node_component(rename = "SortOrder")]
    pub(crate) sort_order: SortOrder,
    #[node_component(rename = "UpdateCollider", default = true)]
    pub(crate) update_collider: bool,
    #[node_component(rename = "ColliderDetail", default = 8)]
    pub(crate) collider_detail: u32,
    #[node_component(rename = "ColliderOffset")]
    pub(crate) collider_offset: f32,
    #[node_component(rename = "Points", group = super::descriptor::PointValues)]
    pub(super) shape: ShapeSpline,
    #[node_component(skip)]
    revision: u64,
    #[node_component(skip)]
    pub(super) bounds: Rect,
}

impl Default for Terrain2D {
    fn default() -> Self {
        Self {
            profile: Handle::new(AssetId::NIL),
            spline_detail: 16,
            corner_angle_threshold: DEFAULT_CORNER_ANGLE_THRESHOLD,
            fill_pixels_per_unit: 100.0,
            world_space_uv: false,
            stretch_uv: false,
            color: Color::WHITE,
            sort_layer: SortLayer::new(0),
            sort_order: SortOrder::new(0),
            update_collider: true,
            collider_detail: 8,
            collider_offset: 0.0,
            shape: ShapeSpline::default(),
            revision: 0,
            bounds: Rect::ZERO,
        }
    }
}

impl Terrain2D {
    pub fn profile(&self) -> AssetRef<ShapeProfile> {
        AssetRef::new(self.profile.id())
    }

    pub fn set_profile(&mut self, profile: AssetRef<ShapeProfile>) {
        if self.profile.id() != profile.id() {
            self.set_profile_handle(Handle::new(profile.id()));
        }
    }

    pub fn with_profile(mut self, profile: AssetRef<ShapeProfile>) -> Self {
        self.set_profile(profile);
        self
    }

    pub fn spline_detail(&self) -> u32 {
        self.spline_detail
    }

    pub fn set_spline_detail(&mut self, spline_detail: u32) -> Result<(), Terrain2DError> {
        if !(1..=64).contains(&spline_detail) {
            return Err(Terrain2DError::Detail);
        }
        self.spline_detail = spline_detail;
        Ok(())
    }

    pub fn with_spline_detail(mut self, spline_detail: u32) -> Result<Self, Terrain2DError> {
        self.set_spline_detail(spline_detail)?;
        Ok(self)
    }

    /// The turn, in radians, above which a corner sprite replaces the joint at a point.
    pub fn corner_angle_threshold(&self) -> f32 {
        self.corner_angle_threshold
    }

    /// Refuses an angle outside 0 to pi radians.
    pub fn set_corner_angle_threshold(&mut self, corner_angle_threshold: f32) -> Result<(), Terrain2DError> {
        if !(0.0..=PI).contains(&corner_angle_threshold) {
            return Err(Terrain2DError::CornerAngle);
        }
        self.corner_angle_threshold = corner_angle_threshold;
        Ok(())
    }

    pub fn with_corner_angle_threshold(mut self, corner_angle_threshold: f32) -> Result<Self, Terrain2DError> {
        self.set_corner_angle_threshold(corner_angle_threshold)?;
        Ok(self)
    }

    pub fn fill_pixels_per_unit(&self) -> f32 {
        self.fill_pixels_per_unit
    }

    pub fn set_fill_pixels_per_unit(&mut self, fill_pixels_per_unit: f32) -> Result<(), Terrain2DError> {
        if !fill_pixels_per_unit.is_finite() || fill_pixels_per_unit <= 0.0 {
            return Err(Terrain2DError::FillPixelsPerUnit);
        }
        self.fill_pixels_per_unit = fill_pixels_per_unit;
        Ok(())
    }

    pub fn with_fill_pixels_per_unit(mut self, fill_pixels_per_unit: f32) -> Result<Self, Terrain2DError> {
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

    pub fn set_color(&mut self, color: Color) {
        self.color = color;
    }

    pub fn with_color(mut self, color: Color) -> Self {
        self.color = color;
        self
    }

    pub fn sort_layer(&self) -> SortLayer {
        self.sort_layer
    }

    pub fn set_sort_layer(&mut self, sort_layer: SortLayer) {
        self.sort_layer = sort_layer;
    }

    pub fn with_sort_layer(mut self, sort_layer: SortLayer) -> Self {
        self.sort_layer = sort_layer;
        self
    }

    pub fn sort_order(&self) -> SortOrder {
        self.sort_order
    }

    pub fn set_sort_order(&mut self, sort_order: SortOrder) {
        self.sort_order = sort_order;
    }

    pub fn with_sort_order(mut self, sort_order: SortOrder) -> Self {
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

    pub fn set_collider_detail(&mut self, collider_detail: u32) -> Result<(), Terrain2DError> {
        if !(1..=64).contains(&collider_detail) {
            return Err(Terrain2DError::Detail);
        }
        self.collider_detail = collider_detail;
        Ok(())
    }

    pub fn with_collider_detail(mut self, collider_detail: u32) -> Result<Self, Terrain2DError> {
        self.set_collider_detail(collider_detail)?;
        Ok(self)
    }

    pub fn collider_offset(&self) -> f32 {
        self.collider_offset
    }

    pub fn set_collider_offset(&mut self, collider_offset: f32) -> Result<(), Terrain2DError> {
        if !collider_offset.is_finite() {
            return Err(Terrain2DError::NonFinite);
        }
        self.collider_offset = collider_offset;
        Ok(())
    }

    pub fn with_collider_offset(mut self, collider_offset: f32) -> Result<Self, Terrain2DError> {
        self.set_collider_offset(collider_offset)?;
        Ok(self)
    }

    /// The spline the terrain's outline follows; it is closed unless the shape is an
    /// open line.
    pub fn spline(&self) -> &Spline2D {
        &self.shape.spline
    }

    /// The style of each point of [`Self::spline`], in point order.
    pub fn point_styles(&self) -> &SplineData<ShapePointStyle> {
        &self.shape.styles
    }

    /// Replaces the spline and the style of each of its points; refused when the styles
    /// do not number the points or a height is invalid.
    pub fn set_spline(
        &mut self,
        spline: Spline2D,
        point_styles: SplineData<ShapePointStyle>,
    ) -> Result<(), Terrain2DError> {
        let shape = ShapeSpline {
            spline,
            styles: point_styles,
        };
        shape.validate()?;
        self.replace_shape(shape);
        Ok(())
    }

    /// Point `index` of [`Self::spline`], or `None` past its end.
    pub fn get_point(&self, index: usize) -> Option<SplinePoint2D> {
        self.shape.spline.points().get(index).copied()
    }

    /// Replaces point `index` and its style. Changing one tangent of a `Continuous`
    /// point turns the other to face it, keeping that tangent's length.
    pub fn set_point(
        &mut self,
        index: usize,
        mut point: SplinePoint2D,
        style: ShapePointStyle,
    ) -> Result<(), Terrain2DError> {
        style.validate()?;
        let previous = self.get_point(index).ok_or(Terrain2DError::PointIndex)?;
        if point.mode == SplineTangentMode::Continuous {
            if point.out_tangent != previous.out_tangent && point.in_tangent == previous.in_tangent {
                point.in_tangent =
                    (-point.out_tangent.to_glam().normalize_or_zero() * point.in_tangent.length()).to_script();
            } else if point.in_tangent != previous.in_tangent && point.out_tangent == previous.out_tangent {
                point.out_tangent =
                    (-point.in_tangent.to_glam().normalize_or_zero() * point.out_tangent.length()).to_script();
            }
        }
        self.edit_points(|points, styles| {
            points[index] = point;
            styles[index] = style;
        })
    }

    pub fn insert_point(
        &mut self,
        index: usize,
        point: SplinePoint2D,
        style: ShapePointStyle,
    ) -> Result<(), Terrain2DError> {
        style.validate()?;
        if index > self.shape.spline.points().len() {
            return Err(Terrain2DError::PointIndex);
        }
        self.edit_points(|points, styles| {
            points.insert(index, point);
            styles.insert(index, style);
        })
    }

    pub fn remove_point(&mut self, index: usize) -> Result<(), Terrain2DError> {
        if index >= self.shape.spline.points().len() {
            return Err(Terrain2DError::PointIndex);
        }
        self.edit_points(|points, styles| {
            points.remove(index);
            styles.remove(index);
        })
    }

    /// Fills `results` (cleared first) with the outline the terrain draws, flattened at
    /// its spline detail, and returns the number of its points.
    pub fn get_outline(&self, results: &mut Vec<Vector2>) -> usize {
        Self::compute_outline(&self.shape.spline, self.spline_detail, results)
    }

    /// Fills `results` (cleared first) with the outline a terrain on `spline` draws: a
    /// straight side flattens to its end point and a curved segment to `detail` samples,
    /// `detail` taken within 1..=64. A closed outline runs counterclockwise from the
    /// first point without repeating it; a closed spline needs three points and an open
    /// one two, or the outline is empty. Returns the number of its points.
    pub fn compute_outline(spline: &Spline2D, detail: u32, results: &mut Vec<Vector2>) -> usize {
        outline::compute(spline, detail, results);
        results.len()
    }

    /// Where `Spline2D::split` at `fraction` inserts its point, and the style that
    /// point takes: the height blends between the segment's ends, the sprite variant is
    /// the segment start's and the corner flag is set. `None` when the spline has no
    /// segment; refused when the styles do not number the points, a height is invalid or
    /// the fraction is not finite.
    pub fn split_style(
        spline: &Spline2D,
        point_styles: &SplineData<ShapePointStyle>,
        fraction: f32,
    ) -> Result<Option<(usize, ShapePointStyle)>, Terrain2DError> {
        let count = spline.points().len();
        let styles = point_styles.values();
        if styles.len() != count {
            return Err(Terrain2DError::PointStyleCount);
        }
        styles.iter().try_for_each(ShapePointStyle::validate)?;
        if !fraction.is_finite() {
            return Err(Terrain2DError::NonFinite);
        }
        let Some((segment, u)) = spline_segment_at(count, spline.closed(), fraction) else {
            return Ok(None);
        };
        let inserted = ShapePointStyle::between(&styles[segment], &styles[(segment + 1) % count], u);
        Ok(Some((segment + 1, inserted)))
    }

    pub fn local_bounds(&self) -> Rect {
        self.bounds
    }

    pub(super) fn revision(&self) -> u64 {
        self.revision
    }

    pub(crate) fn validate_fields(&self) -> Result<(), Terrain2DError> {
        if !(1..=64).contains(&self.spline_detail) || !(1..=64).contains(&self.collider_detail) {
            return Err(Terrain2DError::Detail);
        }
        if !(0.0..=PI).contains(&self.corner_angle_threshold) {
            return Err(Terrain2DError::CornerAngle);
        }
        if !self.fill_pixels_per_unit.is_finite() || self.fill_pixels_per_unit <= 0.0 {
            return Err(Terrain2DError::FillPixelsPerUnit);
        }
        if !self.collider_offset.is_finite() {
            return Err(Terrain2DError::NonFinite);
        }
        self.shape.validate()
    }

    /// Applies `edit` to copies of the points and styles and keeps the result when the
    /// points still form a spline.
    fn edit_points(
        &mut self,
        edit: impl FnOnce(&mut Vec<SplinePoint2D>, &mut Vec<ShapePointStyle>),
    ) -> Result<(), Terrain2DError> {
        let mut points = self.shape.spline.points().to_vec();
        let mut styles = self.shape.styles.values().to_vec();
        edit(&mut points, &mut styles);
        let spline = Spline2D::default()
            .with_points(points)?
            .with_closed(self.shape.spline.closed());
        self.replace_shape(ShapeSpline {
            spline,
            styles: SplineData::new(styles),
        });
        Ok(())
    }

    /// Stores `shape`, counting a revision when it differs.
    fn replace_shape(&mut self, shape: ShapeSpline) {
        if self.shape != shape {
            self.shape = shape;
            self.revision = self.revision.wrapping_add(1);
        }
    }

    pub(super) fn mesh_settings(&self) -> ShapeMeshSettings {
        ShapeMeshSettings {
            spline_detail: self.spline_detail,
            corner_angle_threshold: self.corner_angle_threshold,
            fill_pixels_per_unit: self.fill_pixels_per_unit,
            stretch_uv: self.stretch_uv,
        }
    }
}
