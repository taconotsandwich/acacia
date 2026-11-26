// ---------------------------------------------------------------------------
// Physics-backed collision providers
// ---------------------------------------------------------------------------

#[cfg(all(feature = "particles2d", feature = "physics-2d"))]
struct PhysicsCollisionProvider2D<'a> {
    world: &'a PhysicsWorld2D,
}

#[cfg(all(feature = "particles2d", feature = "physics-2d"))]
impl CollisionProvider for PhysicsCollisionProvider2D<'_> {
    fn raycast(&self, prev: Vec3, curr: Vec3, layers: u32) -> Option<ParticleCollisionEvent> {
        let origin = prev.truncate();
        let delta = curr.truncate() - origin;
        let max_distance = delta.length();
        if max_distance <= 1.0e-6 || !max_distance.is_finite() {
            return None;
        }
        let hit = self.world.raycast(
            origin,
            delta / max_distance,
            max_distance,
            PhysicsQuery2D {
                layers: Some(layers),
                trigger_mode: QueryTriggerMode2D::Collide,
                ignore: None,
            },
        )?;
        Some(ParticleCollisionEvent::new(
            hit.point.extend(0.0),
            hit.normal.extend(0.0),
            Some(hit.entity),
        ))
    }
}
