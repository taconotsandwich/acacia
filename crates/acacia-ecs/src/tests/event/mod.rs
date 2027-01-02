use super::*;
use acacia_core::engine::EntityBits;
use alloc::vec;

#[derive(Debug, PartialEq)]
struct Damage(u32);
impl Event for Damage {}

#[derive(Debug, PartialEq)]
struct Heal(u32);
impl Event for Heal {}

#[test]
fn send_swap_read_cycle() {
    let mut events = Events::new();
    events.register::<Damage>();
    events.send(Damage(10));
    events.send(Damage(20));
    events.swap_all();
    let read = events.read_queue::<Damage>().unwrap();
    assert_eq!(&*read, &[Damage(10), Damage(20)]);
}

#[test]
fn double_buffer_events_gone_after_second_swap() {
    let mut events = Events::new();
    events.register::<Damage>();
    events.send(Damage(5));
    events.swap_all();
    assert_eq!(&*events.read_queue::<Damage>().unwrap(), &[Damage(5)]);
    events.swap_all();
    assert!(events.read_queue::<Damage>().unwrap().is_empty());
}

#[test]
fn multiple_event_types_coexist() {
    let mut events = Events::new();
    events.register::<Damage>();
    events.register::<Heal>();
    events.send(Damage(30));
    events.send(Heal(15));
    events.swap_all();
    assert_eq!(&*events.read_queue::<Damage>().unwrap(), &[Damage(30)]);
    assert_eq!(&*events.read_queue::<Heal>().unwrap(), &[Heal(15)]);
}

#[test]
fn empty_read_returns_empty_slice() {
    let mut events = Events::new();
    events.register::<Damage>();
    events.swap_all();
    assert!(events.read_queue::<Damage>().unwrap().is_empty());
}

#[test]
fn read_before_any_send_returns_empty() {
    let mut events = Events::new();
    events.register::<Damage>();
    assert!(events.read_queue::<Damage>().unwrap().is_empty());
}

#[test]
#[should_panic(expected = "Damage")]
fn read_refuses_a_live_send_queue() {
    let mut events = Events::new();
    events.register::<Damage>();
    let _writer = events.send_queue::<Damage>();
    let _ = events.read_queue::<Damage>();
}

#[test]
#[should_panic(expected = "Damage")]
fn conflicting_event_borrow_panics_with_type_name() {
    let mut events = Events::new();
    events.register::<Damage>();
    let _read = events.read_queue::<Damage>().unwrap();
    let _write = events.send_queue::<Damage>();
}

#[test]
#[should_panic(expected = "not registered")]
fn unregistered_event_send_panics() {
    let mut events = Events::new();
    events.send(Damage(1));
}

#[test]
fn current_frame_publication_does_not_replay_or_change_buffered_delivery() {
    let mut queue = EventQueue::new();
    queue.send(Damage(1));
    queue.send_current(Damage(2));
    assert_eq!(queue.read().iter().map(|event| event.0).collect::<Vec<_>>(), vec![2]);
    queue.swap();
    assert_eq!(queue.read().iter().map(|event| event.0).collect::<Vec<_>>(), vec![1]);
    queue.swap();
    assert!(queue.read().is_empty());
}

#[test]
fn reserve_provisions_additional_events_on_both_sides_of_a_swap() {
    let mut queue = EventQueue::new();
    queue.send(Damage(1));
    queue.swap();
    queue.send(Damage(2));
    queue.reserve(16);

    let (_, allocations) = acacia_benchmark_support::allocations_during(|| {
        for value in 10..26 {
            queue.send(Damage(value));
        }
        queue.swap();
        for value in 30..46 {
            queue.send(Damage(value));
        }
    });

    assert_eq!(allocations, 0);
    let expected: Vec<_> = core::iter::once(Damage(2)).chain((10..26).map(Damage)).collect();
    assert_eq!(queue.read(), expected);
    queue.swap();
    assert_eq!(queue.read(), (30..46).map(Damage).collect::<Vec<_>>());
}

#[test]
fn targeted_events_follow_double_buffer_and_do_not_leak_to_broadcast() {
    let mut world = crate::World::new();
    world.register_event::<Damage>();
    let a = world.spawn();
    let b = world.spawn();

    assert!(world.send_event_to(a, Damage(10)));
    assert!(world.send_event_to(a, Damage(20)));
    assert!(world.send_event_to(b, Damage(30)));
    assert!(world.read_events_for::<Damage>(a).unwrap().is_empty());

    world.swap_events();
    assert!(world.read_events::<Damage>().unwrap().is_empty());
    assert_eq!(&*world.read_events_for::<Damage>(a).unwrap(), &[Damage(10), Damage(20)]);
    assert_eq!(&*world.read_events_for::<Damage>(a).unwrap(), &[Damage(10), Damage(20)]);
    assert_eq!(&*world.read_events_for::<Damage>(b).unwrap(), &[Damage(30)]);

    world.swap_events();
    assert!(world.read_events_for::<Damage>(a).unwrap().is_empty());
    assert!(world.read_events_for::<Damage>(b).unwrap().is_empty());
}

#[test]
fn targeted_queue_goes_with_entity_and_reused_index_sees_no_old_events() {
    let mut world = crate::World::new();
    world.register_event::<Damage>();
    let first = world.spawn();
    let survivor = world.spawn();

    assert!(world.send_event_to(first, Damage(1)));
    assert!(world.send_event_to(survivor, Damage(2)));
    world.swap_events();
    assert!(world.send_event_to(first, Damage(3)));
    assert_eq!(&*world.read_events_for::<Damage>(first).unwrap(), &[Damage(1)]);

    assert!(world.despawn(first));
    assert!(world.read_events_for::<Damage>(first).unwrap().is_empty());
    assert!(!world.send_event_to(first, Damage(4)));

    let reused = world.spawn();
    assert_eq!(reused.index(), first.index());
    assert_ne!(reused.generation(), first.generation());
    assert!(world.read_events_for::<Damage>(reused).unwrap().is_empty());

    world.swap_events();
    assert!(world.read_events_for::<Damage>(first).unwrap().is_empty());
    assert!(world.read_events_for::<Damage>(reused).unwrap().is_empty());
    assert!(world.read_events_for::<Damage>(survivor).unwrap().is_empty());
}
