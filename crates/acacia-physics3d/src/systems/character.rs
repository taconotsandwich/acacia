use acacia_core::Entity;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_ecs::system::param::{Query, ResMut};
use acacia_ecs::{Active, Deactivated, IncludeInactive, Transform3D};
use acacia_physics_core::{
    CharacterHit, CharacterMotionBuffer3D, CharacterWorldQuery, CollisionFlags, PhysicsLayerMask,
    clear_deactivated_controller_state, resolve_character_motion, update_character_controller_state,
};
use glam::{Quat, Vec3};

use crate::components::{CharacterController3D, CharacterShape3D, ColliderShape3D};
use crate::queries::PhysicsQueryFilter3D;
use crate::resources::PhysicsWorld3D;

pub use acacia_physics_core::MAX_DEPENETRATION_PER_FRAME;

#[doc(hidden)]
pub fn shape_to_query(shape: &CharacterShape3D) -> ColliderShape3D {
    match shape {
        CharacterShape3D::Capsule { half_height, radius } => ColliderShape3D::Capsule {
            half_height: *half_height,
            radius: *radius,
        },
        CharacterShape3D::Box { half_extents } => ColliderShape3D::Box {
            half_extents: *half_extents,
        },
    }
}

struct WorldQuery3D<'a>(&'a PhysicsWorld3D);

impl WorldQuery3D<'_> {
    fn make_query(layers: u32, ignore: Option<Entity>) -> PhysicsQueryFilter3D {
        PhysicsQueryFilter3D {
            layers: Some(PhysicsLayerMask::new(layers)),
            ignore,
            ..PhysicsQueryFilter3D::default()
        }
    }
}

impl CharacterWorldQuery<Vec3> for WorldQuery3D<'_> {
    fn depenetration(
        &self,
        shape: &CharacterShape3D,
        position: Vec3,
        skin_width: f32,
        layers: u32,
        ignore: Option<Entity>,
    ) -> Vec3 {
        self.0.depenetration(
            &shape_to_query(shape),
            position,
            Quat::IDENTITY,
            skin_width,
            Self::make_query(layers, ignore),
        )
    }

    fn shape_cast(
        &self,
        shape: &CharacterShape3D,
        origin: Vec3,
        direction: Vec3,
        max_distance: f32,
        layers: u32,
        ignore: Option<Entity>,
    ) -> Option<CharacterHit<Vec3>> {
        self.0
            .shape_cast(
                &shape_to_query(shape),
                origin,
                Quat::IDENTITY,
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
    controller: &CharacterController3D,
    start_position: Vec3,
    motion: Vec3,
    physics_world: &PhysicsWorld3D,
    self_entity: Option<Entity>,
) -> (Vec3, CollisionFlags, Option<Entity>, Vec3) {
    resolve_character_motion(
        controller,
        start_position,
        motion,
        &WorldQuery3D(physics_world),
        self_entity,
    )
}

pub fn character_move_3d(
    mut query: Query<'_, (Entity, &'static mut CharacterController3D, &'static mut Transform3D), Active>,
    mut motion_buffer: ResMut<CharacterMotionBuffer3D>,
    physics_world: ResMut<PhysicsWorld3D>,
) {
    motion_buffer.aggregate_motions();

    for (entity, mut controller, mut transform) in query.iter_mut() {
        let motion = motion_buffer.motion_map.remove(&entity).unwrap_or(Vec3::ZERO);
        let (new_position, flags, ground_entity, ground_normal) = resolve_motion(
            &controller,
            transform.local_position().to_glam(),
            motion,
            &physics_world,
            Some(entity),
        );
        update_character_controller_state(
            &mut controller,
            transform.local_position().to_glam(),
            new_position,
            flags,
            ground_entity,
            ground_normal,
        );
        transform.set_local_position(new_position.to_script());
    }
    motion_buffer.motion_map.clear();
}

/// Reset transient state on controllers that became inactive.
pub fn character_clear_deactivated_3d(
    mut controllers: Query<'_, &'static mut CharacterController3D, IncludeInactive, Deactivated<CharacterController3D>>,
) {
    for (_, mut controller) in controllers.iter_mut() {
        clear_deactivated_controller_state(&mut controller);
    }
}

#[cfg(test)]
#[path = "../tests/systems/character/mod.rs"]
mod tests;
