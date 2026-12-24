//! Cross-crate engine helpers and seal supertraits for `acacia-ecs`.

use alloc::vec::Vec;

use acacia_core::{ComponentTypeId, Entity};
#[cfg(feature = "dimension-2d")]
use glam::Vec2;
#[cfg(feature = "dimension-3d")]
use glam::{Quat, Vec3};

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::transform_propagation::changed_since_propagation;
#[cfg(feature = "dimension-2d")]
use crate::transform2d::Space2D;
#[cfg(feature = "dimension-3d")]
use crate::transform3d::Space3D;
use crate::{ActivityPolicy, CollisionFilter, Component, Resource, Tags, World};
#[cfg(feature = "dimension-2d")]
use crate::{Transform2D, WorldTransform2D};
#[cfg(feature = "dimension-3d")]
use crate::{Transform3D, WorldTransform3D};

/// Seal supertrait for [`crate::QueryPolicy`], holding engine query dispatch
/// metadata so game crates cannot implement `QueryPolicy`.
pub trait QueryPolicySeal {
    const KIND: ActivityPolicy;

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

/// Whether `entity`'s local transform or parent changed since world transforms
/// were last propagated. The stored [`WorldTransform2D`] of such a node and of
/// its descendants does not show the change yet.
#[cfg(feature = "dimension-2d")]
pub fn transform_2d_changed(world: &World, entity: Entity) -> bool {
    changed_since_propagation::<Space2D>(world, entity)
}

/// Whether `entity`'s local transform or parent changed since world transforms
/// were last propagated. The stored [`WorldTransform3D`] of such a node and of
/// its descendants does not show the change yet.
#[cfg(feature = "dimension-3d")]
pub fn transform_3d_changed(world: &World, entity: Entity) -> bool {
    changed_since_propagation::<Space3D>(world, entity)
}

/// The component types whose own system writes the world transform of each node
/// that has one, as a bone socket does. The local transform of such a node
/// does not say where it is.
#[derive(Default)]
pub struct WorldPlacedComponents(Vec<ComponentTypeId>);

impl Resource for WorldPlacedComponents {}

impl WorldPlacedComponents {
    /// Record that `C`'s system places the nodes that have a `C`.
    pub fn register<C: Component>(world: &mut World) {
        if world.get_resource::<Self>().is_none() {
            world.insert_resource(Self::default());
        }
        let types = &mut world.resource_mut::<Self>().0;
        let id = ComponentTypeId::of::<C>();
        if !types.contains(&id) {
            types.push(id);
        }
    }

    /// Whether `entity` has one of these components.
    pub fn place(&self, world: &World, entity: Entity) -> bool {
        self.0.iter().any(|&id| world.has_component_by_id(entity, id))
    }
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

#[cfg(test)]
#[path = "tests/engine.rs"]
mod tests;
