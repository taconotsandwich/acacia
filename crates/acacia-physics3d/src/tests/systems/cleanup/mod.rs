use acacia_core::Entity;
use acacia_ecs::World;
use acacia_ecs::system::function_system::{IntoSystem, System};

use super::physics_cleanup_3d;
use crate::test_support::{Cleanup, Cleanups, TestBackend};
use crate::{Collider3D, Joint3D, PhysicsWorld3D, Rigidbody3D};

fn world_recording(cleanups: &Cleanups) -> World {
    let mut world = World::new();
    world.register_component::<Rigidbody3D>("Rigidbody3D");
    world.register_component::<Collider3D>("Collider3D");
    world.register_component::<Joint3D>("Joint3D");
    world.insert_resource(PhysicsWorld3D::from_backend(Box::new(TestBackend::recording_cleanups(
        cleanups,
    ))));
    world
}

fn run_cleanup(world: &mut World) {
    let mut system = physics_cleanup_3d.into_system();
    system.initialize(world);
    system.run(world);
}

fn spawn_with<T: Send + Sync + 'static>(world: &mut World, component: T) -> Entity {
    let entity = world.spawn();
    world.add_component(entity, component);
    entity
}

fn sorted(mut entities: Vec<Entity>) -> Vec<Entity> {
    entities.sort_unstable();
    entities
}

#[test]
fn cleanup_hands_the_backend_the_active_bodies_bare_colliders_and_joints() {
    let cleanups = Cleanups::default();
    let mut world = world_recording(&cleanups);
    let body = spawn_with(&mut world, Rigidbody3D::default());
    let bare_collider = spawn_with(&mut world, Collider3D::default());
    let joint = spawn_with(&mut world, Joint3D::default());
    let disabled_joint = spawn_with(&mut world, Joint3D::default());
    world.set_component_enabled::<Joint3D>(disabled_joint, false);
    let despawned_joint = spawn_with(&mut world, Joint3D::default());
    world.despawn(despawned_joint);

    run_cleanup(&mut world);

    assert_eq!(
        cleanups.take(),
        [Cleanup {
            bodies: sorted(vec![body, bare_collider]),
            joints: vec![joint],
        }],
        "one cleanup: a joint is no body, and only the active joint is live"
    );
}

#[test]
fn each_cleanup_starts_from_empty_live_sets() {
    let cleanups = Cleanups::default();
    let mut world = world_recording(&cleanups);
    let body = spawn_with(&mut world, Rigidbody3D::default());
    let joint = spawn_with(&mut world, Joint3D::default());
    run_cleanup(&mut world);
    assert_eq!(
        cleanups.take(),
        [Cleanup {
            bodies: vec![body],
            joints: vec![joint],
        }]
    );

    world.despawn(body);
    world.remove_component::<Joint3D>(joint);
    run_cleanup(&mut world);

    assert_eq!(cleanups.take(), [Cleanup::default()]);
}
