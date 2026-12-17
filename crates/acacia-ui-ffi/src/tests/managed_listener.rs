use super::*;

#[test]
fn a_dropped_listener_queues_its_handle_until_a_dispatch_takes_it_or_play_exit_forgets_it() {
    assert!(
        ManagedListener::resolve(0).is_none(),
        "the null handle names no delegate"
    );
    let listener = ManagedListener::resolve(0x5157_0001).expect("a handle resolves");
    assert_eq!(listener.owner(), UIListenerHostKind::Managed);
    assert_eq!(listener.owner_instance(), None);
    assert!(!released().contains(&0x5157_0001), "the slot holds the handle");

    drop(listener);
    assert!(released().contains(&0x5157_0001));

    let mut world = World::new();
    release_handles(&mut world);
    assert!(
        released().contains(&0x5157_0001),
        "a world with no managed dispatch keeps the handle for a later frame"
    );

    forget_released_handles().expect("the reset cannot fail");
    assert!(!released().contains(&0x5157_0001));
}
