//! `character_move_2d` — kinematic character motion resolution powered by
//! [`acacia_physics_core::resolve_character_motion`].

use acacia_core::{Entity, Vector2};
use acacia_ecs::system::param::{Query, ResMut};
use acacia_ecs::{Active, Deactivated, IncludeInactive, PhysicsLayerMask, Transform2D};
use acacia_physics_core::{
    CharacterHit, CharacterMotionBuffer2D, CharacterWorldQuery, CollisionFlags, clear_deactivated_controller_state,
    resolve_character_motion, update_character_controller_state,
};

use crate::components::{CharacterController2D, CharacterShape2D, Rigidbody2D, WorldId2D};
use crate::queries::PhysicsQueryFilter2D;
use crate::resources::{PhysicsWorld2D, PhysicsWorlds2D};

/// The collider shape a controller of `shape` sweeps; `None` for a shape
/// that has no collider form.
#[doc(hidden)]
pub fn shape_to_query(shape: &CharacterShape2D) -> Option<crate::components::ColliderShape2D> {
    match shape {
        CharacterShape2D::Capsule { half_height, radius } => {
            Some(crate::components::ColliderShape2D::capsule(*half_height, *radius))
        }
        CharacterShape2D::Box { half_extents } => Some(crate::components::ColliderShape2D::box_shape(*half_extents)),
        _ => None,
    }
}

struct WorldQuery2D<'a>(&'a PhysicsWorld2D);

impl WorldQuery2D<'_> {
    fn make_query(layers: PhysicsLayerMask, ignore: Option<Entity>) -> PhysicsQueryFilter2D {
        PhysicsQueryFilter2D {
            layers: (layers != PhysicsLayerMask::ALL).then_some(layers),
            ignore,
            ..PhysicsQueryFilter2D::default()
        }
    }
}

impl CharacterWorldQuery<Vector2> for WorldQuery2D<'_> {
    fn depenetration(
        &self,
        shape: &CharacterShape2D,
        position: Vector2,
        skin_width: f32,
        layers: PhysicsLayerMask,
        ignore: Option<Entity>,
    ) -> Vector2 {
        let Some(shape) = shape_to_query(shape) else {
            return Vector2::ZERO;
        };
        self.0
            .depenetration(&shape, position, 0.0, skin_width, Self::make_query(layers, ignore))
    }

    fn shape_cast(
        &self,
        shape: &CharacterShape2D,
        origin: Vector2,
        direction: Vector2,
        max_distance: f32,
        layers: PhysicsLayerMask,
        ignore: Option<Entity>,
    ) -> Option<CharacterHit<Vector2>> {
        let shape = shape_to_query(shape)?;
        self.0
            .shape_cast(
                &shape,
                origin,
                0.0,
                direction,
                max_distance,
                Self::make_query(layers, ignore),
            )
            .map(|hit| CharacterHit {
                entity: hit.entity,
                normal: hit.normal,
                distance: hit.distance,
            })
    }
}

#[doc(hidden)]
pub fn resolve_motion(
    controller: &CharacterController2D,
    start_position: Vector2,
    motion: Vector2,
    physics_world: &PhysicsWorld2D,
    self_entity: Option<Entity>,
) -> (Vector2, CollisionFlags, Option<Entity>, Vector2) {
    resolve_character_motion(
        controller,
        start_position,
        motion,
        &WorldQuery2D(physics_world),
        self_entity,
    )
}

/// Drain `CharacterMotionBuffer2D` and resolve each active character controller's
/// motion against its physics world.
pub fn character_move_2d(
    mut query: Query<
        '_,
        (
            Entity,
            &'static mut CharacterController2D,
            &'static mut Transform2D,
            Option<&'static Rigidbody2D>,
        ),
        Active,
    >,
    mut motion_buffer: ResMut<CharacterMotionBuffer2D>,
    physics_worlds: ResMut<PhysicsWorlds2D>,
) {
    motion_buffer.aggregate_motions();

    for (entity, mut controller, mut transform, rb) in query.iter_mut() {
        let motion = motion_buffer.motion_map.remove(&entity).unwrap_or(Vector2::ZERO);
        let world_id = rb.map(|r| WorldId2D(r.world_id())).unwrap_or_default();
        let Some(physics_world) = physics_worlds.get(world_id) else {
            let new_position = transform.local_position() + motion;
            update_character_controller_state(
                &mut controller,
                transform.local_position(),
                new_position,
                CollisionFlags::NONE,
                None,
                Vector2::ZERO,
            );
            transform.set_local_position(new_position);
            continue;
        };

        let (new_position, flags, ground_entity, ground_normal) = resolve_motion(
            &controller,
            transform.local_position(),
            motion,
            physics_world,
            Some(entity),
        );
        update_character_controller_state(
            &mut controller,
            transform.local_position(),
            new_position,
            flags,
            ground_entity,
            ground_normal,
        );
        transform.set_local_position(new_position);
    }
    motion_buffer.motion_map.clear();
}

/// Reset transient state on controllers that became inactive.
pub fn character_clear_deactivated_2d(
    mut controllers: Query<'_, &'static mut CharacterController2D, IncludeInactive, Deactivated<CharacterController2D>>,
) {
    for (_, mut controller) in controllers.iter_mut() {
        clear_deactivated_controller_state(&mut controller);
    }
}

#[cfg(test)]
#[path = "../tests/systems/character/mod.rs"]
mod tests;
