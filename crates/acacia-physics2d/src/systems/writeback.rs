//! Rapier → ECS writeback. Mirrors the 3D pattern at
//! crates/acacia-physics/src/systems/writeback.rs:10-51 — writes BOTH
//! `GlobalTransform2D` (so next sync sees the latest position) AND
//! `LocalTransform2D` (so propagation renders consistently), plus the
//! `PrevGlobalTransform2D` shadow (inserted lazily via Commands if absent).

use acacia_core::{ComponentTypeId, Entity};
use acacia_ecs::hierarchy::Parent;
use acacia_ecs::system::param::{Query, Res};
use acacia_ecs::{Commands, GlobalTransform2D, LocalTransform2D, World};
use glam::Vec2;

use crate::components::{BodyType, PrevGlobalTransform2D, Rigidbody2D};
use crate::conversions::pos_angle_from_pose;
use crate::resources::{PhysicsWorld2D, PhysicsWorlds2D};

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
>;

pub fn physics_writeback_2d(
    mut query: WritebackQuery<'_>,
    worlds: Res<PhysicsWorlds2D>,
    mut commands: Commands,
) {
    for (entity, rb, transform, global_transform, maybe_prev, maybe_parent) in query.iter_mut() {
        if rb.body_type == BodyType::Static {
            continue;
        }
        let Some(w) = worlds.get(rb.world) else {
            continue;
        };
        let Some(body_handle) = w.lookup_body(entity) else {
            continue;
        };
        let Some(body) = w.rigid_body_set.get(body_handle) else {
            continue;
        };

        let prev_pos = global_transform.position;
        let prev_rot = global_transform.rotation;
        let prev_scale = global_transform.scale;

        let (world_pos, world_angle) = pos_angle_from_pose(body.position());

        // Update GlobalTransform2D so the next FixedUpdate's sync reads the
        // current rapier-driven position.
        global_transform.position = world_pos;
        global_transform.rotation = world_angle;

        // Update LocalTransform2D: parent-relative if parent has a rapier body
        // in the same world, otherwise world == local (root entity).
        if let Some(parent) = maybe_parent {
            if let Some(parent_body) = w
                .lookup_body(parent.0)
                .and_then(|h| w.rigid_body_set.get(h))
            {
                let (parent_pos, parent_rot) = pos_angle_from_pose(parent_body.position());
                let inv = -parent_rot;
                let (c, s) = (inv.cos(), inv.sin());
                let rel = world_pos - parent_pos;
                transform.position = Vec2::new(c * rel.x - s * rel.y, s * rel.x + c * rel.y);
                transform.rotation = world_angle - parent_rot;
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
    let snapshots = collect_writeback_data(world);
    for (entity, new_global, new_local, new_prev) in snapshots {
        world.add_component(entity, new_global);
        world.add_component(entity, new_local);
        world.add_component(entity, new_prev);
    }
}

fn collect_writeback_data(
    world: &World,
) -> Vec<(
    Entity,
    GlobalTransform2D,
    LocalTransform2D,
    PrevGlobalTransform2D,
)> {
    let rb_tid = ComponentTypeId::of::<Rigidbody2D>();
    let worlds = world.resource::<PhysicsWorlds2D>();
    let mut out = Vec::new();
    for table in world.archetypes().tables_iter() {
        if !table.has_component(rb_tid) {
            continue;
        }
        for entity in table.entities() {
            let entity = *entity;
            let rb = match world.get_component::<Rigidbody2D>(entity) {
                Some(r) => *r,
                None => continue,
            };
            if rb.body_type == BodyType::Static {
                continue;
            }
            let Some(w) = worlds.get(rb.world) else {
                continue;
            };
            let Some(body_handle) = w.lookup_body(entity) else {
                continue;
            };
            let Some(body) = w.rigid_body_set.get(body_handle) else {
                continue;
            };

            let prev_gt = world
                .get_component::<GlobalTransform2D>(entity)
                .copied()
                .unwrap_or(GlobalTransform2D::identity());

            let (world_pos, world_angle) = pos_angle_from_pose(body.position());
            let new_global = GlobalTransform2D {
                position: world_pos,
                rotation: world_angle,
                scale: prev_gt.scale,
            };

            let parent_entity = world.get_component::<Parent>(entity).map(|p| p.0);
            let new_local = if let Some(pe) = parent_entity {
                if let Some(parent_body) = w.lookup_body(pe).and_then(|h| w.rigid_body_set.get(h)) {
                    let (parent_pos, parent_rot) = pos_angle_from_pose(parent_body.position());
                    let inv = -parent_rot;
                    let (c, s) = (inv.cos(), inv.sin());
                    let rel = world_pos - parent_pos;
                    LocalTransform2D {
                        position: Vec2::new(c * rel.x - s * rel.y, s * rel.x + c * rel.y),
                        rotation: world_angle - parent_rot,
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
    out
}

// Silence unused-import warning when only the exclusive path is exercised.
#[allow(dead_code)]
fn _kept(_: &PhysicsWorld2D) {}
