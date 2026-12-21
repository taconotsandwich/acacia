use super::*;

#[test]
fn a_dropped_listener_queues_its_handle_until_a_dispatch_takes_it_or_play_exit_forgets_it() {
    assert!(ManagedListener::new(0).is_none(), "the null handle names no delegate");

    // An unarmed listener (e.g. when registration failed) must not queue its
    // handle on drop, because C# frees the handle immediately on failure.
    let failed = ManagedListener::new(0x5157_0000).expect("a handle resolves");
    drop(failed);
    assert!(!released().contains(&0x5157_0000));

    let listener = ManagedListener::new(0x5157_0001).expect("a handle resolves");
    assert_eq!(listener.owner(), UIListenerHostKind::Managed);
    assert_eq!(listener.owner_instance(), None);
    listener.arm();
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
