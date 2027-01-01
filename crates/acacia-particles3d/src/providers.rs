use acacia_core::Vector3;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_physics3d::queries::{PhysicsQueryFilter3D, QueryTriggerMode3D};
use acacia_physics3d::{PhysicsLayerMask, PhysicsWorld3D};
use acacia_vfx::engine::component_kit::{CollisionHit, CollisionProvider};

pub(crate) struct PhysicsCollisionProvider3D<'a> {
    pub(crate) world: &'a PhysicsWorld3D,
}

impl CollisionProvider for PhysicsCollisionProvider3D<'_> {
    fn raycast(&self, prev: Vector3, curr: Vector3, layers: u32) -> Option<CollisionHit> {
        let delta = curr - prev;
        let max_distance = delta.length();
        if max_distance <= 1.0e-6 || !max_distance.is_finite() {
            return None;
        }
        let hit = self.world.raycast(
            prev.to_glam(),
            delta.to_glam(),
            max_distance,
            PhysicsQueryFilter3D {
                layers: Some(PhysicsLayerMask::new(layers)),
                trigger_mode: QueryTriggerMode3D::Collide,
                hit_backfaces: false,
                ignore: None,
            },
        )?;
        Some(CollisionHit::new(
            hit.point.to_script(),
            hit.normal.to_script(),
            Some(hit.entity),
        ))
    }
}
