use super::*;
use acacia_core::engine::EntityBits;

#[test]
fn physics_worlds_cleanup_alive_set_reuses_capacity() {
    // No world is created in this test, so the backend factory is never
    // invoked — hence the `unreachable!` factory.
    let mut worlds = PhysicsWorlds2D::from_backend_factory(
        Arc::new(|_gravity: Vector2| -> Box<dyn PhysicsBackend2D> { unreachable!() }),
        Vector2::ZERO,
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

#[test]
fn worlds_are_walked_in_id_order_whatever_order_they_were_made_in() {
    let queries = crate::test_support::Queries::default();
    let mut worlds = crate::test_support::recording_worlds(&queries, Vector2::ZERO);
    let made = [11, 3, 0, 15, 6, 1, 12, 9, 4, 14, 2, 8, 13, 5, 10, 7];
    for id in made {
        worlds.get_or_default(WorldId2D(id));
    }
    let mut sorted = made;
    sorted.sort_unstable();

    let walked: Vec<u32> = worlds.iter().map(|(id, _)| id.0).collect();
    let walked_mut: Vec<u32> = worlds.iter_mut().map(|(id, _)| id.0).collect();

    assert_eq!(
        walked, sorted,
        "events of several worlds reach readers in a different order on each run"
    );
    assert_eq!(walked_mut, sorted);
}
