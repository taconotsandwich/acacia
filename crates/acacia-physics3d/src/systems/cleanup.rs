use acacia_core::Entity;
use acacia_ecs::system::param::{Query, ResMut};
use acacia_ecs::Active;

use crate::components::Rigidbody3D;
use crate::resources::PhysicsWorld3D;

/// Runs before PhysicsSync. Finds entities that are tracked by PhysicsWorld3D
/// but no longer have a Rigidbody3D component (e.g. they were despawned), and
/// removes their bodies from Rapier. This prevents orphaned Rapier bodies and
/// ensures Exit events are emitted for any active collision/trigger pairs.
pub fn physics_cleanup(
    query: Query<(Entity, &Rigidbody3D), Active>,
    mut physics_world: ResMut<PhysicsWorld3D>,
) {
    physics_world.cleanup_dead_with_alive(query.iter().map(|(entity, _rb)| entity));
}

#[cfg(test)]
mod tests {
    use acacia_app::App;
    use glam::{Quat, Vec3};

    use crate::components::{Collider3D, Rigidbody3D};
    use crate::plugin::Physics3DPlugin;
    use crate::resources::PhysicsWorld3D;
    use acacia_ecs::{GlobalTransform3D, LocalTransform3D};

    fn make_transform(pos: Vec3) -> LocalTransform3D {
        LocalTransform3D {
            position: pos,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }

    fn make_global_transform(pos: Vec3) -> GlobalTransform3D {
        GlobalTransform3D {
            position: pos,
            rotation: Quat::IDENTITY,
            scale: Vec3::ONE,
        }
    }

    #[test]
    fn physics_cleanup_removes_dead_bodies() {
        let mut app = App::new();
        app.add_plugin(acacia_node::NodePlugin);
        app.add_plugin(Physics3DPlugin);

        let entity = app.world.spawn();
        app.world.insert(entity, Rigidbody3D::default());
        app.world.insert(entity, Collider3D::sphere(0.5));
        app.world.insert(entity, make_transform(Vec3::ZERO));
        app.world.insert(entity, make_global_transform(Vec3::ZERO));

        app.update();
        assert_eq!(
            app.world.resource::<PhysicsWorld3D>().body_count(),
            1,
            "body should be tracked after first update"
        );

        app.world.despawn(entity);

        app.update();
        assert_eq!(
            app.world.resource::<PhysicsWorld3D>().body_count(),
            0,
            "cleanup should remove body for despawned entity"
        );
    }
}
