//! Backend → ECS writeback. Mirrors the 3D pattern at
//! crates/acacia-physics3d/src/systems/writeback.rs:10-51 — writes BOTH
//! `GlobalTransform2D` (so next sync sees the latest position) AND
//! `LocalTransform2D` (so propagation renders consistently), plus the
//! `PrevGlobalTransform2D` shadow (inserted lazily via Commands if absent).

use acacia_core::{ComponentTypeId, Entity, Resource};
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::system::param::{Query, Res, ResMut};
use acacia_ecs::{Active, Commands, GlobalTransform2D, LocalTransform2D, World};
use glam::Vec2;

use crate::components::{BodyType2D, PrevGlobalTransform2D, Rigidbody2D};
use crate::resources::{PhysicsParentTransformCache2D, PhysicsWorld2D, PhysicsWorlds2D};

/// One entity's writeback payload: its post-step global / local transforms plus
/// the previous-global shadow. `pub` so the backend crate's live-world tests can
/// drive `collect_writeback_data_into`.
pub type WritebackSnapshot2D = (
    Entity,
    GlobalTransform2D,
    LocalTransform2D,
    PrevGlobalTransform2D,
);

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
        &'static mut LocalTransform2D,
        &'static mut GlobalTransform2D,
        Option<&'static mut PrevGlobalTransform2D>,
        Option<&'static Parent>,
    ),
    Active,
>;

pub fn physics_writeback_2d(
    mut query: WritebackQuery<'_>,
    worlds: Res<PhysicsWorlds2D>,
    parent_transforms: Res<PhysicsParentTransformCache2D>,
    mut commands: Commands,
) {
    for (entity, rb, transform, global_transform, maybe_prev, maybe_parent) in query.iter_mut() {
        if rb.body_type == BodyType2D::Static {
            continue;
        }
        let Some(w) = worlds.get(rb.world) else {
            continue;
        };
        let Some((world_pos, world_angle)) = w.body_pose(entity) else {
            continue;
        };

        let prev_pos = global_transform.position;
        let prev_rot = global_transform.rotation;
        let prev_scale = global_transform.scale;

        // Update GlobalTransform2D so the next FixedUpdate's sync reads the
        // current rapier-driven position.
        global_transform.position = world_pos;
        global_transform.rotation = world_angle;

        // Update LocalTransform2D: parent-relative whenever the entity has an
        // ECS parent. Prefer the parent rapier body when available, otherwise
        // use the transform snapshot captured before writeback.
        if let Some(parent) = maybe_parent {
            if let Some((parent_pos, parent_rot)) = w.body_pose(parent.0) {
                let (local_pos, local_rot) =
                    local_from_parent_pose(parent_pos, parent_rot, world_pos, world_angle);
                transform.position = local_pos;
                transform.rotation = local_rot;
                write_prev(
                    &mut commands,
                    entity,
                    maybe_prev,
                    prev_pos,
                    prev_rot,
                    prev_scale,
                );
                continue;
            }
            if let Some(parent_global) = parent_transforms.get(parent.0) {
                let (local_pos, local_rot) =
                    local_from_parent_global(parent_global, world_pos, world_angle);
                transform.position = local_pos;
                transform.rotation = local_rot;
                write_prev(
                    &mut commands,
                    entity,
                    maybe_prev,
                    prev_pos,
                    prev_rot,
                    prev_scale,
                );
                continue;
            }
        }

        transform.position = world_pos;
        transform.rotation = world_angle;
        write_prev(
            &mut commands,
            entity,
            maybe_prev,
            prev_pos,
            prev_rot,
            prev_scale,
        );
    }
}

pub fn cache_parent_transforms_2d(
    globals: Query<(Entity, &'static GlobalTransform2D), Active>,
    mut cache: ResMut<PhysicsParentTransformCache2D>,
) {
    cache.clear();
    for (entity, transform) in globals.iter() {
        cache.insert(entity, *transform);
    }
}

fn local_from_parent_pose(
    parent_pos: Vec2,
    parent_rot: f32,
    world_pos: Vec2,
    world_angle: f32,
) -> (Vec2, f32) {
    let inv = -parent_rot;
    let (c, s) = (inv.cos(), inv.sin());
    let rel = world_pos - parent_pos;
    (
        Vec2::new(c * rel.x - s * rel.y, s * rel.x + c * rel.y),
        world_angle - parent_rot,
    )
}

fn local_from_parent_global(
    parent: &GlobalTransform2D,
    world_pos: Vec2,
    world_angle: f32,
) -> (Vec2, f32) {
    (
        parent.affine().inverse().transform_point2(world_pos),
        world_angle - parent.rotation,
    )
}

fn write_prev(
    commands: &mut Commands,
    entity: Entity,
    maybe_prev: Option<&mut PrevGlobalTransform2D>,
    prev_pos: Vec2,
    prev_rot: f32,
    prev_scale: Vec2,
) {
    let new_prev = PrevGlobalTransform2D {
        position: prev_pos,
        rotation: prev_rot,
        scale: prev_scale,
    };
    if let Some(prev) = maybe_prev {
        *prev = new_prev;
    } else {
        commands.insert(entity, new_prev);
    }
}

/// `&mut World` variant for `App::physics2d_simulate`.
pub fn writeback_2d_exclusive(world: &mut World) {
    // Collect what we need to write: (entity, new_global, new_local, new_prev).
    let mut scratch = world
        .remove_resource::<PhysicsWritebackScratch2D>()
        .unwrap_or_default();
    collect_writeback_data_into(world, &mut scratch.snapshots);
    for (entity, new_global, new_local, new_prev) in scratch.snapshots.iter().copied() {
        world.add_component(entity, new_global);
        world.add_component(entity, new_local);
        if world
            .get_component::<PrevGlobalTransform2D>(entity)
            .is_none()
            || world.is_component_enabled::<PrevGlobalTransform2D>(entity)
        {
            world.add_component(entity, new_prev);
        }
    }
    world.insert_resource(scratch);
}

/// Collect per-entity writeback snapshots for the exclusive path. `pub`
/// (doc-hidden) so the backend crate's live-world tests can drive it directly.
#[doc(hidden)]
pub fn collect_writeback_data_into(world: &World, out: &mut Vec<WritebackSnapshot2D>) {
    let rb_tid = ComponentTypeId::of::<Rigidbody2D>();
    let worlds = world.resource::<PhysicsWorlds2D>();
    out.clear();
    for table in world.archetypes().tables(Active) {
        if !table.has_component(rb_tid) {
            continue;
        }
        for (_, entity) in table.rows(Active) {
            if !world.is_component_enabled::<Rigidbody2D>(entity)
                || (world.get_component::<LocalTransform2D>(entity).is_some()
                    && !world.is_component_enabled::<LocalTransform2D>(entity))
                || (world.get_component::<GlobalTransform2D>(entity).is_some()
                    && !world.is_component_enabled::<GlobalTransform2D>(entity))
            {
                continue;
            }
            let rb = match world.get_component::<Rigidbody2D>(entity) {
                Some(r) => *r,
                None => continue,
            };
            if rb.body_type == BodyType2D::Static {
                continue;
            }
            let Some(w) = worlds.get(rb.world) else {
                continue;
            };
            let Some((world_pos, world_angle)) = w.body_pose(entity) else {
                continue;
            };

            let prev_gt = world
                .get_component::<GlobalTransform2D>(entity)
                .map(|transform| *transform)
                .unwrap_or(GlobalTransform2D::identity());
            let new_global = GlobalTransform2D {
                position: world_pos,
                rotation: world_angle,
                scale: prev_gt.scale,
            };

            let parent_entity = world
                .get_component::<Parent>(entity)
                .filter(|_| world.is_component_enabled::<Parent>(entity))
                .map(|p| p.0);
            let new_local = if let Some(pe) = parent_entity {
                if let Some((parent_pos, parent_rot)) = w.body_pose(pe) {
                    let (position, rotation) =
                        local_from_parent_pose(parent_pos, parent_rot, world_pos, world_angle);
                    LocalTransform2D {
                        position,
                        rotation,
                        scale: prev_gt.scale,
                    }
                } else if let Some(parent_global) =
                    world.get_component::<GlobalTransform2D>(pe).filter(|_| {
                        world.is_active_in_hierarchy(pe)
                            && world.is_component_enabled::<GlobalTransform2D>(pe)
                    })
                {
                    let (position, rotation) =
                        local_from_parent_global(&parent_global, world_pos, world_angle);
                    LocalTransform2D {
                        position,
                        rotation,
                        scale: prev_gt.scale,
                    }
                } else {
                    LocalTransform2D {
                        position: world_pos,
                        rotation: world_angle,
                        scale: prev_gt.scale,
                    }
                }
            } else {
                LocalTransform2D {
                    position: world_pos,
                    rotation: world_angle,
                    scale: prev_gt.scale,
                }
            };

            let new_prev = PrevGlobalTransform2D {
                position: prev_gt.position,
                rotation: prev_gt.rotation,
                scale: prev_gt.scale,
            };

            out.push((entity, new_global, new_local, new_prev));
        }
    }
}

// Silence unused-import warning when only the exclusive path is exercised.
#[allow(dead_code)]
fn _kept(_: &PhysicsWorld2D) {}
