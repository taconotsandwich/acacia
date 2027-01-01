//! Backend → ECS writeback. Mirrors `physics_writeback_3d` in
//! crates/acacia-physics3d/src/systems/writeback.rs — writes BOTH
//! `WorldTransform2D` (so next sync sees the latest position) AND
//! `Transform2D` (so propagation renders consistently), plus the
//! `PrevWorldTransform2D` shadow (inserted lazily via Commands if absent).

use acacia_core::engine::{ToGlam, ToScript};
use acacia_core::{BodyType, Entity, Resource, Vector2};
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::query::filter::With;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, Commands, MutRef, Transform2D, World, WorldTransform2D};
use acacia_physics_core::inspection::{PhysicsDimension, PhysicsInspectionState, PhysicsPhase, PhysicsPhaseGuard};
use hashbrown::HashSet;

use crate::components::{PrevWorldTransform2D, Rigidbody2D, WorldId2D};
use crate::resources::{PhysicsParentTransformCache2D, PhysicsWorld2D, PhysicsWorlds2D};

/// One entity's writeback payload: its post-step global / local transforms plus
/// the previous-global shadow. `pub` so the backend crate's live-world tests can
/// drive `collect_writeback_data_into`.
pub type WritebackSnapshot2D = (Entity, WorldTransform2D, Transform2D, PrevWorldTransform2D);

/// Reusable scratch buffer for the exclusive writeback path. `pub` so the
/// backend crate's live-world tests can exercise capacity reuse.
#[derive(Default)]
pub struct PhysicsWritebackScratch2D {
    /// Collected per-entity writeback snapshots; reused across ticks.
    pub snapshots: Vec<WritebackSnapshot2D>,
}

impl Resource for PhysicsWritebackScratch2D {}

type WritebackQuery<'w> = Query<
    'w,
    (
        Entity,
        &'static Rigidbody2D,
        &'static mut Transform2D,
        &'static mut WorldTransform2D,
        Option<&'static mut PrevWorldTransform2D>,
        Option<&'static Parent>,
    ),
    Active,
>;

pub fn physics_writeback_2d(
    mut query: WritebackQuery<'_>,
    worlds: Res<PhysicsWorlds2D>,
    parent_transforms: Res<PhysicsParentTransformCache2D>,
    mut commands: Commands,
    inspection: Option<Res<PhysicsInspectionState>>,
) {
    let _phase = PhysicsPhaseGuard::begin(inspection.as_deref(), PhysicsDimension::Dim2, PhysicsPhase::Writeback);
    for (entity, rb, mut transform, mut global_transform, maybe_prev, maybe_parent) in query.iter_mut() {
        if rb.body_type() == BodyType::Static {
            continue;
        }
        let Some(w) = worlds.get(WorldId2D(rb.world_id())) else {
            continue;
        };
        let Some((world_pos, world_angle)) = w.body_pose(entity) else {
            continue;
        };

        let prev_pos = global_transform.position();
        let prev_rot = global_transform.rotation();
        let prev_scale = global_transform.scale();

        // Transform2D is parent-relative whenever the entity has an ECS
        // parent. Prefer the parent rapier body when available, otherwise
        // use the transform snapshot captured before writeback.
        let parent = maybe_parent.map(|parent| parent.0);
        let (local_pos, local_rot) =
            if let Some((parent_pos, parent_rot)) = parent.and_then(|parent| w.body_pose(parent)) {
                local_from_parent_pose(parent_pos, parent_rot, world_pos, world_angle)
            } else if let Some(parent_global) = parent.and_then(|parent| parent_transforms.get(parent)) {
                local_from_parent_global(parent_global, world_pos, world_angle)
            } else {
                (world_pos, world_angle)
            };

        // A body that did not move keeps both rows unmarked, so propagation
        // and change filters pass it by. Propagation starts from local
        // changes, so a moved body writes its local pose with its world pose.
        if !acacia_physics_core::f32_slice_bits_equal(
            [prev_pos.x, prev_pos.y, prev_rot],
            [world_pos.x, world_pos.y, world_angle],
        ) || !acacia_physics_core::f32_slice_bits_equal(
            [
                transform.local_position().x,
                transform.local_position().y,
                transform.local_rotation(),
            ],
            [local_pos.x, local_pos.y, local_rot],
        ) {
            // Update WorldTransform2D so the next FixedUpdate's sync reads
            // the current rapier-driven position.
            *global_transform = acacia_ecs::engine::world_transform_2d(
                world_pos.to_glam(),
                world_angle,
                global_transform.scale().to_glam(),
            );
            transform.set_local_position(local_pos);
            transform.set_local_rotation(local_rot);
        }
        write_prev(&mut commands, entity, maybe_prev, prev_pos, prev_rot, prev_scale);
    }
}

/// Keeps the world transform of every parent of a rigidbody for the
/// writeback, which asks for no other. A world without a parented body keeps
/// none and reads no transform.
pub fn cache_parent_transforms_2d(
    body_parents: Query<&'static Parent, Active, With<Rigidbody2D>>,
    globals: Query<(Entity, &'static WorldTransform2D), Active>,
    mut cache: ResMut<PhysicsParentTransformCache2D>,
) {
    cache.clear();
    let parents: HashSet<Entity> = body_parents.iter().map(|parent| parent.0).collect();
    if parents.is_empty() {
        return;
    }
    for (entity, transform) in globals.iter() {
        if parents.contains(&entity) {
            cache.insert(entity, *transform);
        }
    }
}

fn local_from_parent_pose(
    parent_pos: Vector2,
    parent_rot: f32,
    world_pos: Vector2,
    world_angle: f32,
) -> (Vector2, f32) {
    let inv = -parent_rot;
    let (c, s) = (inv.cos(), inv.sin());
    let rel = world_pos - parent_pos;
    (
        Vector2::new(c * rel.x - s * rel.y, s * rel.x + c * rel.y),
        world_angle - parent_rot,
    )
}

fn local_from_parent_global(parent: &WorldTransform2D, world_pos: Vector2, world_angle: f32) -> (Vector2, f32) {
    (
        parent
            .to_matrix()
            .to_glam()
            .inverse()
            .transform_point2(world_pos.to_glam())
            .to_script(),
        world_angle - parent.rotation(),
    )
}

fn write_prev(
    commands: &mut Commands,
    entity: Entity,
    maybe_prev: Option<MutRef<'_, PrevWorldTransform2D>>,
    prev_pos: Vector2,
    prev_rot: f32,
    prev_scale: Vector2,
) {
    let new_prev = PrevWorldTransform2D {
        position: prev_pos,
        rotation: prev_rot,
        scale: prev_scale,
    };
    if let Some(mut prev) = maybe_prev {
        prev.write_if_changed(new_prev);
    } else {
        commands.insert(entity, new_prev);
    }
}

/// `&mut World` variant for `App::physics_2d_simulate`.
pub fn writeback_2d_exclusive(world: &mut World) {
    // Collect what we need to write: (entity, new_global, new_local, new_prev).
    let mut scratch = world.remove_resource::<PhysicsWritebackScratch2D>().unwrap_or_default();
    collect_writeback_data_into(world, &mut scratch.snapshots);
    for (entity, new_global, new_local, new_prev) in scratch.snapshots.iter().copied() {
        world.add_component(entity, new_global);
        world.add_component(entity, new_local);
        world.add_component(entity, new_prev);
    }
    world.insert_resource(scratch);
}

/// Collect per-entity writeback snapshots for the exclusive path. `pub`
/// (doc-hidden) so the backend crate's live-world tests can drive it directly.
#[doc(hidden)]
pub fn collect_writeback_data_into(world: &World, out: &mut Vec<WritebackSnapshot2D>) {
    let worlds = world.resource::<PhysicsWorlds2D>();
    out.clear();
    world.query_each::<(Entity, &Rigidbody2D), Active, ()>(|(entity, rb)| {
        if rb.body_type() == BodyType::Static {
            return;
        }
        let Some(w) = worlds.get(WorldId2D(rb.world_id())) else {
            return;
        };
        let Some((world_pos, world_angle)) = w.body_pose(entity) else {
            return;
        };

        let prev_gt = world
            .get_component::<WorldTransform2D>(entity)
            .map(|transform| *transform)
            .unwrap_or(WorldTransform2D::identity());
        let new_global =
            acacia_ecs::engine::world_transform_2d(world_pos.to_glam(), world_angle, prev_gt.scale().to_glam());

        let parent_entity = world.get_component::<Parent>(entity).map(|p| p.0);
        let new_local = if let Some(pe) = parent_entity {
            if let Some((parent_pos, parent_rot)) = w.body_pose(pe) {
                let (position, rotation) = local_from_parent_pose(parent_pos, parent_rot, world_pos, world_angle);
                Transform2D::identity()
                    .with_local_position(position)
                    .with_local_rotation(rotation)
                    .with_local_scale(prev_gt.scale())
            } else {
                match world
                    .get_component::<WorldTransform2D>(pe)
                    .filter(|_| world.is_active_in_hierarchy(pe))
                {
                    Some(parent_global) => {
                        let (position, rotation) = local_from_parent_global(&parent_global, world_pos, world_angle);
                        Transform2D::identity()
                            .with_local_position(position)
                            .with_local_rotation(rotation)
                            .with_local_scale(prev_gt.scale())
                    }
                    _ => Transform2D::identity()
                        .with_local_position(world_pos)
                        .with_local_rotation(world_angle)
                        .with_local_scale(prev_gt.scale()),
                }
            }
        } else {
            Transform2D::identity()
                .with_local_position(world_pos)
                .with_local_rotation(world_angle)
                .with_local_scale(prev_gt.scale())
        };

        let new_prev = PrevWorldTransform2D {
            position: prev_gt.position(),
            rotation: prev_gt.rotation(),
            scale: prev_gt.scale(),
        };

        out.push((entity, new_global, new_local, new_prev));
    });
}

// Silence unused-import warning when only the exclusive path is exercised.
#[allow(dead_code)]
fn _kept(_: &PhysicsWorld2D) {}

#[cfg(test)]
#[path = "../tests/systems/writeback/mod.rs"]
mod tests;
