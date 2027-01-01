use acacia_core::Vector3;
use acacia_core::engine::{ToGlam, ToScript};
use acacia_physics2d::{PhysicsLayerMask, PhysicsQueryFilter2D, PhysicsWorld2D, QueryTriggerMode2D};
use acacia_vfx::engine::component_kit::{CollisionHit, CollisionProvider};

pub(crate) struct PhysicsCollisionProvider2D<'a> {
    pub(crate) world: &'a PhysicsWorld2D,
}

impl CollisionProvider for PhysicsCollisionProvider2D<'_> {
    fn raycast(&self, prev: Vector3, curr: Vector3, layers: u32) -> Option<CollisionHit> {
        let origin = prev.to_glam().truncate();
        let delta = curr.to_glam().truncate() - origin;
        let max_distance = delta.length();
        if max_distance <= 1.0e-6 || !max_distance.is_finite() {
            return None;
        }
        let hit = self.world.raycast(
            origin.to_script(),
            (delta / max_distance).to_script(),
            max_distance,
            PhysicsQueryFilter2D {
                layers: Some(PhysicsLayerMask::new(layers)),
                trigger_mode: QueryTriggerMode2D::Collide,
                ignore: None,
            },
        )?;
        Some(CollisionHit::new(
            hit.point.to_glam().extend(0.0).to_script(),
            hit.normal.to_glam().extend(0.0).to_script(),
            Some(hit.entity),
        ))
    }
}
