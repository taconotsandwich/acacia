//! Engine-internal helpers and validated check/apply hooks for `acacia-terrain2d`.

use acacia_core::AssetId;
#[cfg(feature = "render-2d")]
use acacia_core::Entity;
#[cfg(feature = "render-2d")]
use acacia_ecs::World;
use acacia_loader::Handle;

#[cfg(feature = "render-2d")]
use crate::render::terrain_sort_key;
use crate::{
    ShapeAngleRange, ShapeCornerSprite, ShapeFill, ShapePointStyle, ShapeProfile, ShapeProfileError,
    StoredShapeProfile, Terrain2D, Terrain2DError,
};

/// The loaded asset a terrain holds, for the engine code that loads and reads
/// it. Scripts name assets by reference.
pub trait Terrain2DProfileHandle: Sized {
    fn profile_handle(&self) -> &Handle<ShapeProfile>;

    fn set_profile_handle(&mut self, profile: Handle<ShapeProfile>);

    #[must_use]
    fn with_profile_handle(mut self, profile: Handle<ShapeProfile>) -> Self {
        self.set_profile_handle(profile);
        self
    }
}

impl Terrain2DProfileHandle for Terrain2D {
    fn profile_handle(&self) -> &Handle<ShapeProfile> {
        &self.profile
    }

    fn set_profile_handle(&mut self, profile: Handle<ShapeProfile>) {
        self.profile = profile;
    }
}

/// The key the 2D pass orders the terrain of `entity` by, and picking its hits:
/// its sort layer and order, or its place in the sorting group around it.
#[cfg(feature = "render-2d")]
pub fn terrain_2d_sort_key(world: &World, entity: Entity, terrain: &Terrain2D) -> u128 {
    acacia_render2d::engine::contributed_sort_key(world, entity, terrain_sort_key(terrain))
}

/// Validate all settings, the spline and the point styles of `terrain`.
pub fn validate_terrain_2d(terrain: &Terrain2D) -> Result<(), Terrain2DError> {
    terrain.validate_fields()
}

/// Validate a mutation to `current`, returning the updated validated copy.
pub fn check_terrain_2d(
    current: &Terrain2D,
    change: impl FnOnce(&mut Terrain2D) -> Result<(), Terrain2DError>,
) -> Result<Terrain2D, Terrain2DError> {
    let mut updated = current.clone();
    change(&mut updated)?;
    updated.validate_fields()?;
    Ok(updated)
}

/// Replace `target` with a validated `Terrain2D`.
pub fn apply_terrain_2d(target: &mut Terrain2D, validated: Terrain2D) {
    *target = validated;
}

/// The place of `error` in C# `Terrain2DError`.
pub const fn terrain_2d_error_code(error: &Terrain2DError) -> u8 {
    error.code()
}

/// Validate the style of one point: its height must be finite and non-negative.
pub fn validate_shape_point_style(style: &ShapePointStyle) -> Result<(), Terrain2DError> {
    style.validate()
}

/// Construct a `ShapeProfile` from its parts.
pub fn new_shape_profile(
    fill: ShapeFill,
    angle_ranges: Vec<ShapeAngleRange>,
    corners: Vec<ShapeCornerSprite>,
) -> ShapeProfile {
    ShapeProfile {
        fill,
        angle_ranges,
        corners,
    }
}

/// Return the fill settings of `profile`.
pub fn shape_profile_fill(profile: &ShapeProfile) -> ShapeFill {
    profile.fill
}

/// Return the edge angle ranges of `profile`.
pub fn shape_profile_angle_ranges(profile: &ShapeProfile) -> &[ShapeAngleRange] {
    &profile.angle_ranges
}

/// Return the corner sprites of `profile`.
pub fn shape_profile_corners(profile: &ShapeProfile) -> &[ShapeCornerSprite] {
    &profile.corners
}

/// Return every asset dependency referenced by `profile`.
pub fn shape_profile_dependencies(profile: &ShapeProfile) -> Vec<AssetId> {
    profile.dependency_ids()
}

/// Validate a stored profile and build its runtime representation.
pub fn shape_profile_from_stored(stored: StoredShapeProfile) -> Result<ShapeProfile, ShapeProfileError> {
    ShapeProfile::build_from_stored(stored)
}
