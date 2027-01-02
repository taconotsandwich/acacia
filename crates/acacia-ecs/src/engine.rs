//! Cross-crate engine helpers and seal supertraits for `acacia-ecs`.

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use acacia_core::engine::ToScript;
use alloc::vec::Vec;

use acacia_core::{ComponentTypeId, Entity};
#[cfg(feature = "dimension-2d")]
use glam::Vec2;
#[cfg(feature = "dimension-3d")]
use glam::{Quat, Vec3};

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
use crate::transform_propagation::changed_since_propagation;
#[cfg(feature = "dimension-2d")]
use crate::transform2d::{Space2D, blend_2d};
#[cfg(feature = "dimension-3d")]
use crate::transform3d::Space3D;
use crate::{ActivityPolicy, Bundle, CollisionFilter, Component, PhysicsLayerMask, Resource, Tags, World};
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
pub const fn collision_filter_matches_query(filter: CollisionFilter, mask: PhysicsLayerMask) -> bool {
    filter.matches_query(mask)
}

/// Register the [`Tags`] component on `world`.
pub fn register_tags(world: &mut World) -> acacia_core::ComponentTypeId {
    Tags::register_in(world)
}

/// Spawn `bundle` as the last child of `parent`, for a system that gives one
/// parent thousands of children: [`World::set_parent`] searches the parent's
/// list for the child, which a child that was just spawned is never on.
///
/// # Panics
///
/// Panics if `parent` is not alive.
pub fn spawn_child<B: Bundle>(world: &mut World, parent: Entity, bundle: B) -> Entity {
    world.spawn_child(parent, bundle)
}

/// [`World::despawn_recursive`] each of `doomed`, for a system that takes
/// thousands of children from `parent` at once: its list is rewritten once
/// for all of them, not once for each.
pub fn despawn_children(world: &mut World, parent: Entity, doomed: &[Entity]) {
    world.despawn_children(parent, doomed);
}

/// Construct a [`WorldTransform2D`] from world-space components.
#[cfg(feature = "dimension-2d")]
#[inline]
pub fn world_transform_2d(position: Vec2, rotation: f32, scale: Vec2) -> WorldTransform2D {
    WorldTransform2D::from_parts(position.to_script(), rotation, scale.to_script())
}

/// Construct a [`WorldTransform3D`] from world-space components.
#[cfg(feature = "dimension-3d")]
#[inline]
pub fn world_transform_3d(position: Vec3, rotation: Quat, scale: Vec3) -> WorldTransform3D {
    WorldTransform3D::from_parts(position.to_script(), rotation.to_script(), scale.to_script())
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

/// Normalized fixed-step overstep fraction `accumulator / fixed_delta_secs` in
/// `[0, 1]`, or `1.0` when `fixed` is absent or has no positive finite delta.
pub fn interpolation_alpha(fixed: Option<&crate::FixedTimestep>) -> f32 {
    fixed
        .filter(|fixed| {
            fixed.fixed_delta_secs.is_finite() && fixed.fixed_delta_secs > 0.0 && fixed.accumulator.is_finite()
        })
        .map_or(1.0, |fixed| {
            (fixed.accumulator / fixed.fixed_delta_secs).clamp(0.0, 1.0)
        })
}

/// Read [`interpolation_alpha`] from `world`'s [`crate::FixedTimestep`]
/// resource, returning `1.0` when absent.
pub fn world_interpolation_alpha(world: &World) -> f32 {
    interpolation_alpha(world.get_resource::<crate::FixedTimestep>().as_deref())
}

/// Blend `previous` toward `current` by `alpha` in `[0, 1]`, taking the
/// shortest angular arc across the `+/- PI` wrap boundary.
#[cfg(feature = "dimension-2d")]
pub fn blend_world_transform_2d(
    previous: &WorldTransform2D,
    current: &WorldTransform2D,
    alpha: f32,
) -> WorldTransform2D {
    blend_2d(previous, current, alpha)
}

/// Change-reader cursor state owned by a renderer watching a
/// [`PreviousPoseReader2D`] for added or mutated interpolation rows.
#[cfg(feature = "dimension-2d")]
pub struct PreviousPoseWatch2D {
    pub driver_added: crate::ChangeReader,
    pub driver_changed: crate::ChangeReader,
    pub previous_added: crate::ChangeReader,
    pub previous_changed: crate::ChangeReader,
}

#[cfg(feature = "dimension-2d")]
impl PreviousPoseWatch2D {
    /// Initialize change cursors from the start of world history.
    pub const fn new() -> Self {
        Self {
            driver_added: crate::ChangeReader::from_start(),
            driver_changed: crate::ChangeReader::from_start(),
            previous_added: crate::ChangeReader::from_start(),
            previous_changed: crate::ChangeReader::from_start(),
        }
    }
}

#[cfg(feature = "dimension-2d")]
impl Default for PreviousPoseWatch2D {
    fn default() -> Self {
        Self::new()
    }
}

/// Engine hook registered by a 2D fixed-step simulation package so renderers
/// can read an active entity's previous fixed-step [`WorldTransform2D`] without
/// depending on that package or storing a second copy of the pose.
#[cfg(feature = "dimension-2d")]
#[derive(Clone, Copy)]
pub struct PreviousPoseReader2D {
    driver_component: ComponentTypeId,
    previous_component: ComponentTypeId,
    read_previous: fn(&World, Entity) -> Option<WorldTransform2D>,
    poll_changes: fn(&World, &mut PreviousPoseWatch2D) -> bool,
}

#[cfg(feature = "dimension-2d")]
impl Resource for PreviousPoseReader2D {}

#[cfg(feature = "dimension-2d")]
impl PreviousPoseReader2D {
    /// Install the 2D previous-pose reader for `(Driver, Previous)` on `world`.
    pub fn register<Driver: Component, Previous: Component>(
        world: &mut World,
        read_previous: fn(&World, Entity) -> Option<WorldTransform2D>,
        poll_changes: fn(&World, &mut PreviousPoseWatch2D) -> bool,
    ) {
        world.insert_resource(Self {
            driver_component: ComponentTypeId::of::<Driver>(),
            previous_component: ComponentTypeId::of::<Previous>(),
            read_previous,
            poll_changes,
        });
    }

    /// Component id of the interpolation driver (such as `Rigidbody2D`).
    pub const fn driver_component(&self) -> ComponentTypeId {
        self.driver_component
    }

    /// Component id of the stored previous pose (such as `PrevWorldTransform2D`).
    pub const fn previous_component(&self) -> ComponentTypeId {
        self.previous_component
    }

    /// Advance `watch` against the registered driver and previous-pose
    /// components and answer whether any row was added or mutated.
    pub fn poll_changes(&self, world: &World, watch: &mut PreviousPoseWatch2D) -> bool {
        (self.poll_changes)(world, watch)
    }

    /// Visit every active entity carrying an interpolated previous pose from
    /// `self`, along with its active 2D-transform-connected [`crate::Children`]
    /// descendants up to the visual-pose ancestor depth bound.
    pub fn for_each_interpolated_entity(&self, world: &World, mut visit: impl FnMut(Entity)) {
        let driver = self.driver_component;
        let previous = self.previous_component;
        let mut stack: smallvec::SmallVec<[(Entity, usize); 16]> = smallvec::SmallVec::new();
        for table in world.archetypes().tables() {
            if table.is_empty() || !table.has_component(driver) || !table.has_component(previous) {
                continue;
            }
            for (_, root) in table.rows() {
                if !world.is_active_in_hierarchy(root) || (self.read_previous)(world, root).is_none() {
                    continue;
                }
                visit(root);
                if world.get_component::<WorldTransform2D>(root).is_none() {
                    continue;
                }
                stack.clear();
                stack.push((root, 0));
                while let Some((parent, depth)) = stack.pop() {
                    let Some(children) = world.get_component::<crate::Children>(parent) else {
                        continue;
                    };
                    let next_depth = depth + 1;
                    for &child in &children.0 {
                        if !world.is_active_in_hierarchy(child) || world.get_component::<Transform2D>(child).is_none() {
                            continue;
                        }
                        if world.has_component_by_id(child, driver)
                            && world.has_component_by_id(child, previous)
                            && (self.read_previous)(world, child).is_some()
                        {
                            continue;
                        }
                        visit(child);
                        if next_depth < MAX_VISUAL_POSE_ANCESTOR_DEPTH
                            && world.get_component::<WorldTransform2D>(child).is_some()
                        {
                            stack.push((child, next_depth));
                        }
                    }
                }
            }
        }
    }
}

#[cfg(feature = "dimension-2d")]
const MAX_VISUAL_POSE_ANCESTOR_DEPTH: usize = 64;

/// Whether `world` has a [`PreviousPoseReader2D`] and any non-empty archetype
/// table carrying both its driver and previous-pose components.
#[cfg(feature = "dimension-2d")]
pub fn has_any_previous_pose_2d(world: &World) -> bool {
    let Some(reader) = world.get_resource::<PreviousPoseReader2D>() else {
        return false;
    };
    let driver = reader.driver_component;
    let previous = reader.previous_component;
    world
        .archetypes()
        .tables()
        .any(|table| !table.is_empty() && table.has_component(driver) && table.has_component(previous))
}

/// Whether `entity` or a 2D-transform-connected active ancestor yields an
/// interpolated previous pose from [`PreviousPoseReader2D`].
#[cfg(feature = "dimension-2d")]
pub fn has_interpolated_pose_2d_in_ancestry(world: &World, entity: Entity) -> bool {
    let Some(reader) = world.get_resource::<PreviousPoseReader2D>().map(|r| *r) else {
        return false;
    };
    if world.has_component_by_id(entity, reader.previous_component)
        && world.has_component_by_id(entity, reader.driver_component)
        && world.is_active_in_hierarchy(entity)
        && (reader.read_previous)(world, entity).is_some()
    {
        return true;
    }
    let Some(first_parent) = world.get_component::<crate::Parent>(entity).map(|p| p.0) else {
        return false;
    };
    if !world.is_active_in_hierarchy(entity) || world.get_component::<Transform2D>(entity).is_none() {
        return false;
    }
    let mut parent = first_parent;
    for step in 0..MAX_VISUAL_POSE_ANCESTOR_DEPTH {
        if !world.is_active_in_hierarchy(parent) || world.get_component::<WorldTransform2D>(parent).is_none() {
            return false;
        }
        if world.has_component_by_id(parent, reader.previous_component)
            && world.has_component_by_id(parent, reader.driver_component)
            && (reader.read_previous)(world, parent).is_some()
        {
            return true;
        }
        if step + 1 >= MAX_VISUAL_POSE_ANCESTOR_DEPTH || world.get_component::<Transform2D>(parent).is_none() {
            return false;
        }
        let Some(next_parent) = world.get_component::<crate::Parent>(parent).map(|p| p.0) else {
            return false;
        };
        parent = next_parent;
    }
    false
}

/// Resolve the visual [`WorldTransform2D`] of `entity` at fixed-step overstep
/// `alpha`, composing local [`Transform2D`] links beneath an interpolated 2D
/// ancestor when `entity` itself carries no interpolated pose.
///
/// Callers check [`has_any_previous_pose_2d`] once per frame before calling
/// this across many entities so scenes without interpolated bodies avoid
/// per-entity lookups.
#[cfg(feature = "dimension-2d")]
pub fn visual_world_transform_2d(
    world: &World,
    entity: Entity,
    current: &WorldTransform2D,
    alpha: f32,
) -> WorldTransform2D {
    if !alpha.is_finite() || alpha >= 1.0 {
        return *current;
    }
    let Some(reader) = world.get_resource::<PreviousPoseReader2D>().map(|r| *r) else {
        return *current;
    };
    if world.has_component_by_id(entity, reader.previous_component)
        && world.has_component_by_id(entity, reader.driver_component)
        && let Some(prev) = (reader.read_previous)(world, entity)
    {
        return blend_2d(&prev, current, alpha);
    }
    let Some(first_parent) = world.get_component::<crate::Parent>(entity).map(|p| p.0) else {
        return *current;
    };
    if !world.is_active_in_hierarchy(entity) {
        return *current;
    }
    let Some(first_local) = world.get_component::<Transform2D>(entity).map(|t| *t) else {
        return *current;
    };
    let mut chain: smallvec::SmallVec<[Transform2D; 8]> = smallvec::SmallVec::new();
    chain.push(first_local);
    let mut parent = first_parent;
    for step in 0..MAX_VISUAL_POSE_ANCESTOR_DEPTH {
        if !world.is_active_in_hierarchy(parent) {
            return *current;
        }
        let Some(parent_gt) = world.get_component::<WorldTransform2D>(parent).map(|t| *t) else {
            return *current;
        };
        if world.has_component_by_id(parent, reader.previous_component)
            && world.has_component_by_id(parent, reader.driver_component)
            && let Some(parent_prev) = (reader.read_previous)(world, parent)
        {
            let mut pose = blend_2d(&parent_prev, &parent_gt, alpha);
            for child_local in chain.iter().rev() {
                pose = pose.combined_with_local(child_local);
            }
            return pose;
        }
        if step + 1 >= MAX_VISUAL_POSE_ANCESTOR_DEPTH {
            return *current;
        }
        let Some(local) = world.get_component::<Transform2D>(parent).map(|t| *t) else {
            return *current;
        };
        let Some(next_parent) = world.get_component::<crate::Parent>(parent).map(|p| p.0) else {
            return *current;
        };
        chain.push(local);
        parent = next_parent;
    }
    *current
}

/// A callback of [`TransformTeleportHooks`]: the teleported nodes with their new
/// world poses.
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub type TransformTeleportHook<Pose> = fn(&mut World, &[(Entity, Pose)]);

/// Callbacks that `World::teleport_transform_2d` and `teleport_transform_3d`
/// invoke after updating the teleported entity and its descendants, so physics
/// and interpolation reset their previous-pose shadow and backend body pose
/// immediately. `Pose` is the world transform of the dimension.
#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
pub struct TransformTeleportHooks<Pose: 'static>(Vec<(core::any::TypeId, TransformTeleportHook<Pose>)>);

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
impl<Pose: 'static> Resource for TransformTeleportHooks<Pose> {}

#[cfg(any(feature = "dimension-2d", feature = "dimension-3d"))]
impl<Pose: 'static> TransformTeleportHooks<Pose> {
    /// Register a callback keyed by `Owner` to run on every teleport of the
    /// dimension.
    pub fn register<Owner: 'static>(world: &mut World, hook: TransformTeleportHook<Pose>) {
        if world.get_resource::<Self>().is_none() {
            world.insert_resource(Self(Vec::new()));
        }
        let hooks = &mut world.resource_mut::<Self>().0;
        let owner = core::any::TypeId::of::<Owner>();
        if !hooks.iter().any(|(existing, _)| *existing == owner) {
            hooks.push((owner, hook));
        }
    }

    pub(crate) fn run(world: &mut World, poses: &[(Entity, Pose)]) {
        let hooks: smallvec::SmallVec<[TransformTeleportHook<Pose>; 4]> = match world.get_resource::<Self>() {
            Some(registry) => registry.0.iter().map(|(_, hook)| *hook).collect(),
            None => return,
        };
        for hook in hooks {
            hook(world, poses);
        }
    }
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
