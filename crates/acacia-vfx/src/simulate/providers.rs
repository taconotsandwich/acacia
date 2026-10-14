// ---------------------------------------------------------------------------
// Physics-backed collision providers
// ---------------------------------------------------------------------------

#[cfg(all(feature = "particles3d", feature = "physics-3d"))]
struct PhysicsCollisionProvider3D<'a> {
    world: &'a PhysicsWorld3D,
}

#[cfg(all(feature = "particles3d", feature = "physics-3d"))]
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
        Some(ParticleCollisionEvent {
            position: hit.point,
            normal: hit.normal,
            collided: Some(hit.entity),
        })
    }
}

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
        Some(ParticleCollisionEvent {
            position: hit.point.extend(0.0),
            normal: hit.normal.extend(0.0),
            collided: Some(hit.entity),
        })
    }
}
