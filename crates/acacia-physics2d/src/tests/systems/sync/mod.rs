use super::*;
use acacia_core::Vector2;
use acacia_core::engine::ToGlam;
use acacia_ecs::World;

#[test]
fn sync_scratch_collectors_reuse_capacity() {
    let mut world = World::new();
    world.register_component::<Rigidbody2D>("Rigidbody2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<Collider2D>("Collider2D");
    world.register_component::<Transform2D>("Transform2D");
    world.register_component::<Parent>("Parent");
    world.register_component::<acacia_ecs::hierarchy::Children>("Children");
    let body = world.spawn();
    world.add_component(body, Rigidbody2D::default());
    world.add_component(body, WorldTransform2D::identity());

    let child = world.spawn();
    world.add_component(
        child,
        Collider2D::default()
            .with_shape(crate::components::ColliderShape2D::Circle { radius: 0.5 })
            .unwrap(),
    );
    world.add_component(child, Transform2D::identity());
    world.set_parent(child, body);

    let mut scratch = PhysicsSyncScratch2D::default();
    scratch.routing.reserve(4);
    scratch.child_colliders.reserve(4);
    scratch.parent_map.reserve(4);
    scratch.body_world_map.reserve(4);
    scratch.interpolation_changes.reserve(4);
    let capacities = (
        scratch.routing.capacity(),
        scratch.child_colliders.capacity(),
        scratch.parent_map.capacity(),
        scratch.body_world_map.capacity(),
        scratch.interpolation_changes.capacity(),
    );

    collect_rigidbody_snapshots_into(&world, &mut scratch.routing);
    collect_child_collider_snapshots_into(&world, &mut scratch.child_colliders);
    collect_parent_map_into(&world, &mut scratch.parent_map);
    scratch.rebuild_body_world_map();
    collect_interpolation_toggles_into(&world, &mut scratch.interpolation_changes);

    assert_eq!(scratch.routing.len(), 1);
    assert_eq!(scratch.child_colliders.len(), 1);
    assert_eq!(scratch.parent_map.get(&child), Some(&body));
    assert_eq!(scratch.body_world_map.get(&body), Some(&WorldId2D(0)));
    assert_eq!(scratch.interpolation_changes.len(), 1);
    assert_eq!(scratch.routing.capacity(), capacities.0);
    assert_eq!(scratch.child_colliders.capacity(), capacities.1);
    assert_eq!(scratch.parent_map.capacity(), capacities.2);
    assert_eq!(scratch.body_world_map.capacity(), capacities.3);
    assert_eq!(scratch.interpolation_changes.capacity(), capacities.4);

    let mut global = world.get_component_mut::<WorldTransform2D>(body).unwrap();
    *global = acacia_ecs::engine::world_transform_2d(
        Vector2::new(2.0, 3.0).to_glam(),
        global.rotation(),
        global.scale().to_glam(),
    );
    collect_rigidbody_snapshots_into(&world, &mut scratch.routing);
    collect_child_collider_snapshots_into(&world, &mut scratch.child_colliders);
    collect_parent_map_into(&world, &mut scratch.parent_map);
    scratch.rebuild_body_world_map();
    collect_interpolation_toggles_into(&world, &mut scratch.interpolation_changes);

    assert_eq!(scratch.routing.capacity(), capacities.0);
    assert_eq!(scratch.child_colliders.capacity(), capacities.1);
    assert_eq!(scratch.parent_map.capacity(), capacities.2);
    assert_eq!(scratch.body_world_map.capacity(), capacities.3);
    assert_eq!(scratch.interpolation_changes.capacity(), capacities.4);
}

#[test]
fn exclusive_sync_observes_component_enable_changes() {
    let mut world = World::new();
    world.register_component::<Rigidbody2D>("Rigidbody2D");
    world.register_component::<Collider2D>("Collider2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    let entity = world.spawn();
    world.add_component(entity, Rigidbody2D::default());
    world.add_component(
        entity,
        Collider2D::default()
            .with_shape(crate::components::ColliderShape2D::Circle { radius: 0.5 })
            .unwrap(),
    );
    world.add_component(
        entity,
        acacia_ecs::engine::world_transform_2d(Vector2::ONE.to_glam(), 0.0, acacia_core::Vector2::ONE.to_glam()),
    );
    let mut scratch = PhysicsSyncScratch2D::default();
    world.set_component_enabled::<Collider2D>(entity, false);
    assert!(!world.set_instance_enabled_by_id(
        entity,
        acacia_core::ComponentTypeId::of::<WorldTransform2D>(),
        0,
        false
    ));
    collect_rigidbody_snapshots_into(&world, &mut scratch.routing);
    assert_eq!(scratch.routing.len(), 1);
    assert!(scratch.routing[0].3.is_none());
    assert_eq!(scratch.routing[0].2.position(), Vector2::ONE);

    world.set_component_enabled::<Rigidbody2D>(entity, false);
    world.set_component_enabled::<Collider2D>(entity, true);
    collect_rigidbody_snapshots_into(&world, &mut scratch.routing);
    collect_child_collider_snapshots_into(&world, &mut scratch.child_colliders);
    collect_interpolation_toggles_into(&world, &mut scratch.interpolation_changes);
    assert!(scratch.routing.is_empty());
    assert!(scratch.interpolation_changes.is_empty());
    assert_eq!(scratch.child_colliders.len(), 1);
    assert_eq!(scratch.child_colliders[0].0, entity);

    world.set_component_enabled::<Rigidbody2D>(entity, true);
    collect_rigidbody_snapshots_into(&world, &mut scratch.routing);
    collect_child_collider_snapshots_into(&world, &mut scratch.child_colliders);
    assert_eq!(scratch.routing.len(), 1);
    assert_eq!(scratch.routing[0].2.position(), Vector2::ONE);
    assert!(scratch.routing[0].3.is_some());
    assert!(scratch.child_colliders.is_empty());
}

#[test]
fn force_routing_skips_a_disabled_rigidbody() {
    let mut world = World::new();
    world.register_component::<Rigidbody2D>("Rigidbody2D");
    let enabled = world.spawn();
    world.add_component(enabled, Rigidbody2D::default());
    let disabled = world.spawn();
    world.add_component(disabled, Rigidbody2D::default());
    world.set_component_enabled::<Rigidbody2D>(disabled, false);

    let routing = collect_world_ids(&world);
    assert_eq!(routing.get(&enabled), Some(&WorldId2D(0)));
    assert_eq!(
        routing.get(&disabled),
        None,
        "a disabled rigidbody must get no force route, as in the scheduled step",
    );
}

/// The entities the scheduled sync hands the backend of world 0 as bodies,
/// in a world of the given pieces.
fn scheduled_sync_bodies(build: impl FnOnce(&mut World)) -> Vec<Entity> {
    use acacia_ecs::system::function_system::{IntoSystem, System};

    use crate::test_support::TestBackend;

    let mut world = World::new();
    world.register_component::<Rigidbody2D>("Rigidbody2D");
    world.register_component::<Collider2D>("Collider2D");
    world.register_component::<WorldTransform2D>("WorldTransform2D");
    world.register_component::<Transform2D>("Transform2D");
    world.register_component::<Parent>("Parent");
    world.register_component::<acacia_ecs::hierarchy::Children>("Children");
    world.insert_resource(PhysicsWorlds2D::from_backend_factory(
        std::sync::Arc::new(|_| Box::new(TestBackend::default())),
        Vector2::ZERO,
    ));
    world.insert_resource(PhysicsSyncScratch2D::default());
    build(&mut world);

    let mut system = physics_sync_2d.into_system();
    system.initialize(&mut world);
    system.run(&mut world);

    world
        .resource::<PhysicsWorlds2D>()
        .get(WorldId2D(0))
        .expect("world 0 exists from the start")
        .backend_as_any()
        .downcast_ref::<TestBackend>()
        .expect("the factory makes test backends")
        .synced
        .clone()
}

#[test]
fn scheduled_sync_gives_a_collider_under_a_body_no_body_of_its_own() {
    let mut pieces = Vec::new();
    let synced = scheduled_sync_bodies(|world| {
        let placed_body = world.spawn();
        world.add_component(placed_body, Rigidbody2D::default());
        world.add_component(placed_body, WorldTransform2D::identity());
        let unplaced_body = world.spawn();
        world.add_component(unplaced_body, Rigidbody2D::default());
        let lone_collider = world.spawn();
        world.add_component(lone_collider, Collider2D::default());
        for body in [placed_body, unplaced_body] {
            let collider = world.spawn();
            world.add_component(collider, Collider2D::default());
            world.set_parent(collider, body);
        }
        pieces.extend([placed_body, lone_collider]);
    });

    assert_eq!(
        synced, pieces,
        "the placed body and the collider under no body are synced as bodies; a collider under a body, placed or \
         not, is not"
    );
}
