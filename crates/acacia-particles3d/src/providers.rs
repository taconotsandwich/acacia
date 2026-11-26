use acacia_physics3d::PhysicsWorld3D;
use acacia_physics3d::queries::{PhysicsQueryFilter3D, QueryTriggerMode3D};
use acacia_vfx::ParticleCollisionEvent;
use acacia_vfx::unstable::component_kit::{
    CollisionProvider, ParticleEventRecords, ParticleEvents,
};
use glam::Vec3;

pub(crate) struct PhysicsCollisionProvider3D<'a> {
    pub(crate) world: &'a PhysicsWorld3D,
}

impl CollisionProvider for PhysicsCollisionProvider3D<'_> {
    fn raycast(&self, prev: Vec3, curr: Vec3, layers: u32) -> Option<ParticleCollisionEvent> {
        let delta = curr - prev;
        let max_distance = delta.length();
        if max_distance <= 1.0e-6 || !max_distance.is_finite() {
            return None;
        }
        let hit = self.world.raycast_query(
            prev,
            delta,
            max_distance,
            PhysicsQueryFilter3D {
                layer_mask: layers,
                trigger_mode: QueryTriggerMode3D::Collide,
                hit_backfaces: false,
                ignore_entity: None,
            },
        )?;
        Some(ParticleEventRecords::collision(
            hit.point,
            hit.normal,
            Some(hit.entity),
        ))
    }
}
