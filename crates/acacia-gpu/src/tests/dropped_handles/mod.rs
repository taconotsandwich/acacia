use super::*;

struct Entry;

#[test]
fn clones_share_one_list_and_take_empties_it_in_push_order() {
    let dropped = DroppedHandles::<Entry>::new();
    let other = dropped.clone();
    let first = Handle::from_bits(1 << 32).unwrap();
    let second = Handle::from_bits((1 << 32) | 1).unwrap();

    dropped.push(first);
    other.push(second);

    assert_eq!(dropped.take(), vec![first, second]);
    assert!(other.take().is_empty());
    assert!(DroppedHandles::<Entry>::default().take().is_empty());
}

#[test]
fn router_routes_to_owning_registry_isolates_worlds_and_reports_drop() {
    static ROUTER: FinalizerRouter<Entry> = FinalizerRouter::new();

    let (first_queue, first_start, first_end) = ROUTER.register();
    let (second_queue, second_start, second_end) = ROUTER.register();
    assert_ne!(first_start, second_start);
    assert!(first_end > first_start);
    assert!(second_end > second_start);

    let h_first = Handle::from_parts(0, first_start).unwrap();
    let h_second = Handle::from_parts(0, second_start).unwrap();
    let h_unsalted = Handle::from_parts(0, 1).unwrap();
    let h_never_issued = Handle::from_parts(0, (u16::MAX as u32) << 16 | 1).unwrap();

    assert_eq!(ROUTER.queue_drop(h_unsalted), FinalizeOutcome::Unknown);
    assert_eq!(ROUTER.queue_drop(h_never_issued), FinalizeOutcome::Unknown);

    assert_eq!(ROUTER.queue_drop(h_first), FinalizeOutcome::Queued);
    assert_eq!(first_queue.take(), vec![h_first]);
    assert!(second_queue.take().is_empty());

    assert_eq!(ROUTER.queue_drop(h_second), FinalizeOutcome::Queued);
    assert!(first_queue.take().is_empty());
    assert_eq!(second_queue.take(), vec![h_second]);

    // Keeping a DroppedHandles clone alive does not prevent unregister on drop.
    let lingering_clone = first_queue.handles();
    drop(first_queue);
    assert_eq!(ROUTER.queue_drop(h_first), FinalizeOutcome::WorldDropped);
    assert!(lingering_clone.is_empty());
    assert_eq!(ROUTER.queue_drop(h_second), FinalizeOutcome::Queued);
    assert_eq!(second_queue.take(), vec![h_second]);
}

#[test]
fn router_recycles_dropped_salts_once_salt_space_is_exhausted() {
    static SMALL_ROUTER: FinalizerRouter<Entry> = FinalizerRouter::with_max_salts(2);

    let (a, a_gen, _) = SMALL_ROUTER.register();
    let (b, b_gen, _) = SMALL_ROUTER.register();
    assert_eq!(salt_of_generation(a_gen), 1);
    assert_eq!(salt_of_generation(b_gen), 2);

    // Exhausted while both live falls back to salt 0 without panicking.
    let (overflow, overflow_gen, _) = SMALL_ROUTER.register();
    assert_eq!(salt_of_generation(overflow_gen), 0);
    assert_eq!(
        SMALL_ROUTER.queue_drop(Handle::from_parts(0, overflow_gen).unwrap()),
        FinalizeOutcome::Unknown
    );
    drop(overflow);

    // Dropping salt 1 lets the next registration reclaim salt 1 without disturbing salt 2.
    drop(a);
    let (c, c_gen, _) = SMALL_ROUTER.register();
    assert_eq!(salt_of_generation(c_gen), 1);
    let hc = Handle::from_parts(0, c_gen).unwrap();
    let hb = Handle::from_parts(0, b_gen).unwrap();
    assert_eq!(SMALL_ROUTER.queue_drop(hc), FinalizeOutcome::Queued);
    assert_eq!(c.take(), vec![hc]);
    assert!(b.take().is_empty());
    assert_eq!(SMALL_ROUTER.queue_drop(hb), FinalizeOutcome::Queued);
    assert_eq!(b.take(), vec![hb]);
}
