use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc as StdArc;

#[test]
fn get_returns_a_clone_and_holds_no_lock() {
    let map: AssetMap<u32, String> = AssetMap::new();
    map.insert(1, "one".to_string());

    // If `get` lent a guard, this second access would be taken while the first
    // was still live. Callers do exactly this: read a handle, then ask the
    // server something that reads the same map again.
    let first = map.get(&1).expect("inserted");
    let second = map.get(&1).expect("still there");
    assert_eq!(first, second);
    assert_eq!(map.get(&2), None);
}

#[test]
fn get_or_insert_with_reports_the_insert_exactly_once() {
    let map: AssetMap<u32, String> = AssetMap::new();

    let (value, inserted) = map.get_or_insert_with(7, || "seven".to_string());
    assert_eq!(value, "seven");
    assert!(inserted);

    let (value, inserted) = map.get_or_insert_with(7, || "other".to_string());
    assert_eq!(value, "seven", "the occupied value wins");
    assert!(!inserted, "a second claim is never reported as an insert");
}

#[test]
fn get_or_insert_with_does_not_run_make_when_occupied() {
    let map: AssetMap<u32, u32> = AssetMap::new();
    map.insert(1, 10);

    let calls = AtomicUsize::new(0);
    let (value, inserted) = map.get_or_insert_with(1, || {
        calls.fetch_add(1, Ordering::SeqCst);
        99
    });
    assert_eq!(value, 10);
    assert!(!inserted);
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[test]
fn concurrent_claims_elect_a_single_inserter() {
    // The property `load` depends on: whichever thread wins, exactly one is
    // told it inserted, so `start_load` runs once per asset.
    let map: StdArc<AssetMap<u32, usize>> = StdArc::new(AssetMap::new());
    let inserters = StdArc::new(AtomicUsize::new(0));

    let threads: Vec<_> = (0..8)
        .map(|i| {
            let map = StdArc::clone(&map);
            let inserters = StdArc::clone(&inserters);
            std::thread::spawn(move || {
                let (_, inserted) = map.get_or_insert_with(1, || i);
                if inserted {
                    inserters.fetch_add(1, Ordering::SeqCst);
                }
            })
        })
        .collect();
    for thread in threads {
        thread.join().expect("claim thread panicked");
    }

    assert_eq!(inserters.load(Ordering::SeqCst), 1);
}

#[test]
fn remove_reports_whether_anything_was_there() {
    let map: AssetMap<u32, u32> = AssetMap::new();
    map.insert(1, 10);
    assert!(map.remove(&1));
    assert!(!map.remove(&1));
    assert_eq!(map.get(&1), None);
}

#[test]
fn snapshot_can_be_walked_while_the_map_is_mutated() {
    // `run_eviction` removes from `handles` while working through what
    // `update_eviction_pool` saw. A borrowed iterator would make that a
    // deadlock on the locked implementation.
    let map: AssetMap<u32, u32> = AssetMap::new();
    for key in 0..4 {
        map.insert(key, key * 10);
    }

    let mut seen = Vec::new();
    for (key, value) in map.snapshot() {
        seen.push((key, value));
        map.remove(&key);
        map.insert(100 + key, value);
    }
    seen.sort_unstable();

    assert_eq!(seen, vec![(0, 0), (1, 10), (2, 20), (3, 30)]);
    assert_eq!(map.get(&103), Some(30));
    assert_eq!(map.get(&3), None);
}

#[test]
fn a_queue_delivers_in_order_and_empties() {
    let (tx, rx) = queue::<u32>();
    assert_eq!(rx.len(), 0);
    assert_eq!(rx.try_recv(), None);

    tx.send(1);
    tx.send(2);
    assert_eq!(rx.len(), 2);
    assert_eq!(rx.try_recv(), Some(1));
    assert_eq!(rx.try_recv(), Some(2));
    assert_eq!(rx.try_recv(), None);
}

#[test]
fn a_cloned_sender_feeds_the_same_queue_from_another_thread() {
    // Provider-backed loads clone the sender into a spawned task; the server
    // drains the receiver on the main thread.
    let (tx, rx) = queue::<u32>();
    let sender = tx.clone();
    std::thread::spawn(move || {
        for value in 0..16 {
            sender.send(value);
        }
    })
    .join()
    .expect("sender thread panicked");

    let mut drained = Vec::new();
    while let Some(value) = rx.try_recv() {
        drained.push(value);
    }
    assert_eq!(drained, (0..16).collect::<Vec<_>>());
}
