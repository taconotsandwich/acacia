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
        let alive = worlds.cleanup_live_entities_mut();
        for index in 0..64 {
            alive.insert(Entity::new(index, 1));
        }
        alive.capacity()
    };
    assert!(capacity >= 64);

    worlds.cleanup_dead_all();

    let alive = worlds.cleanup_live_entities_mut();
    assert_eq!(alive.capacity(), capacity);
    assert!(alive.is_empty());
}
