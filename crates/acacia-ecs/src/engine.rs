//! Cross-crate engine helpers and seal supertraits for `acacia-ecs`.

#[cfg(feature = "dimension-2d")]
use glam::Vec2;
#[cfg(feature = "dimension-3d")]
use glam::{Quat, Vec3};

use crate::{ActivityPolicyKind, CollisionFilter, Tags, World};
#[cfg(feature = "dimension-2d")]
use crate::{Transform2D, WorldTransform2D};
#[cfg(feature = "dimension-3d")]
use crate::{Transform3D, WorldTransform3D};

/// Seal supertrait for [`crate::ActivityPolicy`], holding engine query dispatch
/// metadata so game crates cannot implement `ActivityPolicy`.
pub trait ActivityPolicySeal {
    const KIND: ActivityPolicyKind;

    /// What iteration yields for a row whose query item is `I`.
    type Item<I>;

    fn item<I>(active: bool, item: I) -> Self::Item<I>;
}

/// Whether `filter` matches a query layer mask.
#[inline]
pub const fn collision_filter_matches_query(filter: CollisionFilter, mask: u32) -> bool {
    filter.matches_query(mask)
}

/// Register the [`Tags`] component on `world`.
pub fn register_tags(world: &mut World) -> acacia_core::ComponentTypeId {
    Tags::register_in(world)
}

/// Construct a [`WorldTransform2D`] from world-space components.
#[cfg(feature = "dimension-2d")]
#[inline]
pub const fn world_transform_2d(position: Vec2, rotation: f32, scale: Vec2) -> WorldTransform2D {
    WorldTransform2D::from_parts(position, rotation, scale)
}

/// Construct a [`WorldTransform3D`] from world-space components.
#[cfg(feature = "dimension-3d")]
#[inline]
pub const fn world_transform_3d(position: Vec3, rotation: Quat, scale: Vec3) -> WorldTransform3D {
    WorldTransform3D::from_parts(position, rotation, scale)
}

/// Byte offset of `position` inside [`Transform2D`] for physical ownership tracking.
#[cfg(feature = "dimension-2d")]
pub const TRANSFORM_2D_POSITION_OFFSET: usize = core::mem::offset_of!(Transform2D, position);

/// Byte offset of `rotation` inside [`Transform2D`] for physical ownership tracking.
#[cfg(feature = "dimension-2d")]
pub const TRANSFORM_2D_ROTATION_OFFSET: usize = core::mem::offset_of!(Transform2D, rotation);

/// Byte offset of `scale` inside [`Transform2D`] for physical ownership tracking.
#[cfg(feature = "dimension-2d")]
pub const TRANSFORM_2D_SCALE_OFFSET: usize = core::mem::offset_of!(Transform2D, scale);

/// Byte offset of `position` inside [`Transform3D`] for physical ownership tracking.
#[cfg(feature = "dimension-3d")]
pub const TRANSFORM_3D_POSITION_OFFSET: usize = core::mem::offset_of!(Transform3D, position);

/// Byte offset of `rotation` inside [`Transform3D`] for physical ownership tracking.
#[cfg(feature = "dimension-3d")]
pub const TRANSFORM_3D_ROTATION_OFFSET: usize = core::mem::offset_of!(Transform3D, rotation);

/// Byte offset of `scale` inside [`Transform3D`] for physical ownership tracking.
#[cfg(feature = "dimension-3d")]
pub const TRANSFORM_3D_SCALE_OFFSET: usize = core::mem::offset_of!(Transform3D, scale);
