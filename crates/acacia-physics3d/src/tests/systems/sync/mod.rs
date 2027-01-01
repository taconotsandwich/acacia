use acacia_core::engine::ToGlam;
use acacia_core::{Entity, Quaternion, Vector3};
use acacia_ecs::hierarchy::{Children, Parent};
use acacia_ecs::system::function_system::{IntoSystem, System};
use acacia_ecs::{CollisionFilter, World, WorldTransform3D};

use super::physics_sync_3d;
use crate::test_support::{Body, TestBackend};
use crate::{Collider3D, PhysicsSettings3D, PhysicsWorld3D, Rigidbody3D};

/// The collider each body sync handed the backend, oldest first.
type SyncedColliders = Vec<(Entity, Option<Collider3D>)>;

/// The filter a test gives a collider after adding it, a layer of its own.
const CHANGED_FILTER: CollisionFilter = CollisionFilter { membership: 4, mask: 2 };

/// A placed collider whose filter was written after it was added, so the
/// sync sees a changed collider.
fn spawn_changed_collider(world: &mut World) -> Entity {
    let entity = world.spawn();
    world.add_component(entity, Collider3D::default());
    world.add_component(
        entity,
        acacia_ecs::engine::world_transform_3d(
            Vector3::ZERO.to_glam(),
            Quaternion::IDENTITY.to_glam(),
            Vector3::ONE.to_glam(),
        ),
    );
    world
        .get_component_mut::<Collider3D>(entity)
        .expect("the collider was just added")
        .set_filter(CHANGED_FILTER);
    entity
}

fn test_backend(world: &mut World) -> &mut TestBackend {
    world
        .resource_mut::<PhysicsWorld3D>()
        .into_inner()
        .backend_as_any_mut()
        .downcast_mut::<TestBackend>()
        .expect("the world was built over a test backend")
}

/// Run one sync over a backend that holds a body and a collider for the
/// entity `spawn` makes, so the sync rebuilds the entity's changed collider,
/// and return that entity with the collider each body sync handed the
/// backend.
fn colliders_synced_with_a_rebuild(spawn: impl FnOnce(&mut World) -> Entity) -> (Entity, SyncedColliders) {
    let mut world = World::new();
    world.register_component::<Rigidbody3D>("Rigidbody3D");
    world.register_component::<Collider3D>("Collider3D");
    world.register_component::<WorldTransform3D>("WorldTransform3D");
    world.register_component::<Parent>("Parent");
    world.register_component::<Children>("Children");
    world.insert_resource(PhysicsSettings3D::default());
    world.insert_resource(PhysicsWorld3D::from_backend(Box::new(TestBackend::default())));
    let mut system = physics_sync_3d.into_system();
    system.initialize(&mut world);

    let entity = spawn(&mut world);
    let backend = test_backend(&mut world);
    backend.bodies.insert(entity, Body::default());
    backend.colliders.insert(entity);
    system.run(&mut world);

    (entity, std::mem::take(&mut test_backend(&mut world).synced_colliders))
}

#[test]
fn the_sync_of_a_body_hands_over_the_collider_it_just_rebuilt() {
    let (body, synced) = colliders_synced_with_a_rebuild(|world| {
        let body = spawn_changed_collider(world);
        world.add_component(body, Rigidbody3D::default());
        body
    });

    assert_eq!(
        synced,
        [(body, Some(Collider3D::default().with_filter(CHANGED_FILTER)))],
        "the backend takes the collision groups of a body's collider from the collider the sync hands it"
    );
}

#[test]
fn the_sync_of_a_bare_collider_hands_over_the_collider_it_just_rebuilt() {
    let (bare_collider, synced) = colliders_synced_with_a_rebuild(spawn_changed_collider);

    assert_eq!(
        synced,
        [(bare_collider, Some(Collider3D::default().with_filter(CHANGED_FILTER)))],
        "the backend takes the collision groups of a bare collider from the collider the sync hands it"
    );
}
