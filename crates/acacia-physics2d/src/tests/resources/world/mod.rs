use super::*;

#[test]
fn physics_worlds_cleanup_alive_set_reuses_capacity() {
    // No world is created in this test, so the backend factory is never
    // invoked — hence the `unreachable!` factory.
    let mut worlds = PhysicsWorlds2D::from_backend_factory(
        Arc::new(|_gravity: Vec2| -> Box<dyn PhysicsBackend2D> { unreachable!() }),
        Vec2::ZERO,
    );
    let capacity = {
        let live = worlds.cleanup_live_entities_mut();
        for index in 0..64 {
            live.bodies.insert(Entity::new(index, 1));
            live.joints.insert(Entity::new(index, 1));
        }
        (live.bodies.capacity(), live.joints.capacity())
    };
    assert!(capacity.0 >= 64 && capacity.1 >= 64);

    worlds.cleanup_dead_all();

    let live = worlds.cleanup_live_entities_mut();
    assert_eq!((live.bodies.capacity(), live.joints.capacity()), capacity);
    assert!(live.bodies.is_empty() && live.joints.is_empty());
}
