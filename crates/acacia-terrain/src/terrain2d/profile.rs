//! The ShapeProfile asset: the fill texture, the edge sprites for each range
//! of outline angles, and the corner sprites a Terrain2D draws with.
//!
//! It is authored as an `.acaciadata` document of type
//! `acacia.terrain.shapeprofile`, baked by the generic typed path, and read
//! back here through [`StoredShapeProfile`]. The loader checks the ranges
//! and corners and registers every referenced sprite and texture as a
//! dependency, so they load before the profile is used.

use acacia_core::{Asset, AssetId};
use acacia_loader::error::AssetError;
use acacia_loader::loader::{AssetLoader, LoadContext};
use acacia_loader::Handle;
use acacia_render2d::Sprite;
use serde::{Deserialize, Serialize};

/// The catalog type of a shape profile.
pub const SHAPE_PROFILE_TYPE_NAME: &str = "acacia.terrain.shapeprofile";

/// Which corner sprite replaces a joint: Outer for a convex turn, Inner for
/// a concave one, and the quadrant of the bisector of the two outer normals.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ShapeCornerKind {
    OuterTopLeft,
    OuterTopRight,
    OuterBottomLeft,
    OuterBottomRight,
    InnerTopLeft,
    InnerTopRight,
    InnerBottomLeft,
    InnerBottomRight,
}

/// The fill of a closed shape. There is no fill without a texture.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct ShapeFill {
    pub texture: Option<AssetId>,
    pub normal_map: Option<AssetId>,
    /// World units the fill is inset from the outline; negative grows it.
    pub offset: f32,
}

/// The edge sprites for the segments whose outer normal lies in
/// `[start, end]` degrees (0 is up, counterclockwise positive).
#[derive(Debug, Clone)]
pub struct ShapeAngleRange {
    pub start: f32,
    pub end: f32,
    /// Edge groups draw in ascending order, after the fill.
    pub order: i32,
    /// Variants, picked by a point's sprite variant modulo their count.
    pub sprites: Vec<Handle<Sprite>>,
}

impl ShapeAngleRange {
    /// Whether `degrees` lies in the range, both ends included.
    pub fn contains(&self, degrees: f32) -> bool {
        self.start <= degrees && degrees <= self.end
    }
}

/// The sprite drawn for one corner kind.
#[derive(Debug, Clone)]
pub struct ShapeCornerSprite {
    pub kind: ShapeCornerKind,
    pub sprite: Handle<Sprite>,
}

/// A loaded shape profile.
#[derive(Debug, Clone, Default)]
pub struct ShapeProfile {
    pub fill: ShapeFill,
    pub angle_ranges: Vec<ShapeAngleRange>,
    pub corners: Vec<ShapeCornerSprite>,
}

impl acacia_core::Resource for ShapeProfile {}

impl Asset for ShapeProfile {
    const TYPE_NAME: &'static str = SHAPE_PROFILE_TYPE_NAME;
}

impl ShapeProfile {
    /// The first range containing `degrees`, in authored order; a segment
    /// with no range gets no edge sprite.
    pub fn range_for_angle(&self, degrees: f32) -> Option<&ShapeAngleRange> {
        self.angle_ranges
            .iter()
            .find(|range| range.contains(degrees))
    }

    /// The sprite for a corner kind, if the profile has one.
    pub fn corner_sprite(&self, kind: ShapeCornerKind) -> Option<&Handle<Sprite>> {
        self.corners
            .iter()
            .find(|corner| corner.kind == kind)
            .map(|corner| &corner.sprite)
    }

    /// Every asset the profile references, in authored order: the fill
    /// texture and normal map, the range sprites, then the corner sprites.
    pub fn dependencies(&self) -> Vec<AssetId> {
        let fill = [self.fill.texture, self.fill.normal_map]
            .into_iter()
            .flatten();
        let ranges = self
            .angle_ranges
            .iter()
            .flat_map(|range| range.sprites.iter().map(Handle::id));
        let corners = self.corners.iter().map(|corner| corner.sprite.id());
        fill.chain(ranges).chain(corners).collect()
    }

    /// Checks a stored profile and builds the loaded one, with not-yet-loaded
    /// handles for its sprites.
    pub fn from_stored(stored: StoredShapeProfile) -> Result<Self, ShapeProfileError> {
        if !stored.fill.offset.is_finite() {
            return Err(ShapeProfileError::NonFiniteFillOffset);
        }
        for (index, range) in stored.angle_ranges.iter().enumerate() {
            if !(-180.0..=180.0).contains(&range.start) || !(-180.0..=180.0).contains(&range.end) {
                return Err(ShapeProfileError::RangeOutOfBounds { index });
            }
            if range.start >= range.end {
                return Err(ShapeProfileError::EmptyRange { index });
            }
            if range.sprites.is_empty() {
                return Err(ShapeProfileError::RangeWithoutSprites { index });
            }
            if let Some(first) = stored.angle_ranges[..index]
                .iter()
                .position(|other| other.start < range.end && range.start < other.end)
            {
                return Err(ShapeProfileError::OverlappingRanges {
                    first,
                    second: index,
                });
            }
        }
        for (index, corner) in stored.corners.iter().enumerate() {
            if stored.corners[..index]
                .iter()
                .any(|other| other.kind == corner.kind)
            {
                return Err(ShapeProfileError::DuplicateCorner { kind: corner.kind });
            }
        }

        Ok(Self {
            fill: ShapeFill {
                texture: stored.fill.texture,
                normal_map: stored.fill.normal_map,
                offset: stored.fill.offset,
            },
            angle_ranges: stored
                .angle_ranges
                .into_iter()
                .map(|range| ShapeAngleRange {
                    start: range.start,
                    end: range.end,
                    order: range.order,
                    sprites: range.sprites.into_iter().map(Handle::new).collect(),
                })
                .collect(),
            corners: stored
                .corners
                .into_iter()
                .map(|corner| ShapeCornerSprite {
                    kind: corner.kind,
                    sprite: Handle::new(corner.sprite),
                })
                .collect(),
        })
    }
}

/// Why a stored profile was refused.
#[derive(Debug, Clone, Copy, PartialEq, thiserror::Error)]
pub enum ShapeProfileError {
    #[error("the fill offset is not finite")]
    NonFiniteFillOffset,
    #[error("angle range {index} lies outside [-180, 180]")]
    RangeOutOfBounds { index: usize },
    #[error("angle range {index} does not start before it ends")]
    EmptyRange { index: usize },
    #[error("angle range {index} has no sprites")]
    RangeWithoutSprites { index: usize },
    #[error("angle ranges {first} and {second} overlap")]
    OverlappingRanges { first: usize, second: usize },
    #[error("corner kind {kind:?} appears more than once")]
    DuplicateCorner { kind: ShapeCornerKind },
}

/// The baked form of a shape profile: its `.acaciadata` source as written.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredShapeProfile {
    /// The `.acaciadata` envelope's asset type; read and dropped.
    #[serde(rename = "type", default, skip_serializing_if = "Option::is_none")]
    pub type_name: Option<String>,
    #[serde(default)]
    pub fill: StoredShapeFill,
    #[serde(default)]
    pub angle_ranges: Vec<StoredShapeAngleRange>,
    #[serde(default)]
    pub corners: Vec<StoredShapeCorner>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredShapeFill {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub texture: Option<AssetId>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub normal_map: Option<AssetId>,
    #[serde(default)]
    pub offset: f32,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredShapeAngleRange {
    pub start: f32,
    pub end: f32,
    #[serde(default)]
    pub order: i32,
    pub sprites: Vec<AssetId>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct StoredShapeCorner {
    pub kind: ShapeCornerKind,
    pub sprite: AssetId,
}

/// Loads baked `acacia.terrain.shapeprofile` documents.
pub struct ShapeProfileLoader;

impl AssetLoader for ShapeProfileLoader {
    type Asset = ShapeProfile;

    fn load(&self, bytes: &[u8], ctx: &mut LoadContext) -> Result<ShapeProfile, AssetError> {
        let value = acacia_binary::binary_value::decode(bytes)
            .map_err(|error| AssetError::Deserialize(error.to_string()))?;
        let stored: StoredShapeProfile = acacia_binary::from_value(value)
            .map_err(|error| AssetError::Deserialize(error.to_string()))?;
        let profile = ShapeProfile::from_stored(stored)
            .map_err(|error| AssetError::Deserialize(format!("invalid shape profile: {error}")))?;
        for dependency in profile.dependencies() {
            ctx.add_dependency(dependency);
        }
        Ok(profile)
    }

    fn extensions(&self) -> &[&str] {
        &["acaciadata"]
    }
}

#[cfg(test)]
#[path = "../tests/terrain2d_profile/mod.rs"]
mod tests;
