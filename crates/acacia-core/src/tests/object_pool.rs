use alloc::format;
use alloc::sync::Arc;
use alloc::vec;
use alloc::vec::Vec;
use core::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

use super::*;

/// A pool of numbered values: `create` hands out 0, 1, 2 and so on.
fn numbered(max_size: usize) -> (ObjectPool<usize>, Arc<AtomicUsize>) {
    let made = Arc::new(AtomicUsize::new(0));
    let counter = Arc::clone(&made);
    let pool = ObjectPool::new(
        move || counter.fetch_add(1, Ordering::Relaxed),
        NonZeroUsize::new(max_size).unwrap(),
    );
    (pool, made)
}

fn recorder() -> (Arc<Mutex<Vec<usize>>>, impl FnMut(usize) + Send + Sync + 'static) {
    let log = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&log);
    (log, move |value| sink.lock().unwrap().push(value))
}

fn counts(pool: &ObjectPool<usize>) -> (usize, usize, usize) {
    (pool.count_all(), pool.count_active(), pool.count_inactive())
}

#[test]
fn a_new_pool_is_empty_and_makes_nothing_until_asked() {
    let (pool, made) = numbered(3);

    assert_eq!(counts(&pool), (0, 0, 0));
    assert_eq!(pool.max_size(), 3);
    assert_eq!(made.load(Ordering::Relaxed), 0);
}

#[test]
fn get_reuses_the_most_recently_released_value_before_making_one() {
    let (mut pool, made) = numbered(4);

    let (first, second) = (pool.get(), pool.get());
    assert_eq!((first, second), (0, 1));
    assert_eq!(counts(&pool), (2, 2, 0));

    assert_eq!(pool.release(first), Ok(()));
    assert_eq!(pool.release(second), Ok(()));
    assert_eq!(counts(&pool), (2, 0, 2));

    assert_eq!((pool.get(), pool.get(), pool.get()), (1, 0, 2));
    assert_eq!(made.load(Ordering::Relaxed), 3);
    assert_eq!(counts(&pool), (3, 3, 0));
}

#[test]
fn hooks_run_on_every_value_handed_out_and_taken_back() {
    let (got, on_get) = recorder();
    let (released, on_release) = recorder();
    let (mut on_get, mut on_release) = (on_get, on_release);
    let (pool, _) = numbered(2);
    let mut pool = pool
        .with_on_get(move |value| {
            on_get(*value);
            *value += 10;
        })
        .with_on_release(move |value| {
            on_release(*value);
            *value += 100;
        });

    let value = pool.get();
    assert_eq!(value, 10);
    assert_eq!(pool.release(value), Ok(()));
    assert_eq!(pool.get(), 120);

    assert_eq!(*got.lock().unwrap(), vec![0, 110]);
    assert_eq!(*released.lock().unwrap(), vec![10]);
}

#[test]
fn a_release_past_the_max_size_destroys_the_value() {
    let (destroyed, on_destroy) = recorder();
    let (released, mut on_release) = recorder();
    let (pool, _) = numbered(2);
    let mut pool = pool
        .with_on_release(move |value| on_release(*value))
        .with_on_destroy(on_destroy);

    let values = [pool.get(), pool.get(), pool.get()];
    for value in values {
        assert_eq!(pool.release(value), Ok(()));
    }

    assert_eq!(*released.lock().unwrap(), vec![0, 1, 2]);
    assert_eq!(*destroyed.lock().unwrap(), vec![2]);
    assert_eq!(counts(&pool), (2, 0, 2));
}

#[test]
fn a_release_with_nothing_out_hands_the_value_back_untouched() {
    let (released, mut on_release) = recorder();
    let (pool, _) = numbered(2);
    let mut pool = pool.with_on_release(move |value| on_release(*value));

    assert_eq!(pool.release(7), Err(7));
    let value = pool.get();
    assert_eq!(pool.release(value), Ok(()));
    assert_eq!(pool.release(8), Err(8));

    assert_eq!(*released.lock().unwrap(), vec![0]);
    assert_eq!(counts(&pool), (1, 0, 1));
}

#[test]
fn clear_destroys_the_released_values_and_keeps_the_ones_out() {
    let (destroyed, on_destroy) = recorder();
    let (pool, made) = numbered(4);
    let mut pool = pool.with_on_destroy(on_destroy);

    let values = [pool.get(), pool.get(), pool.get()];
    assert_eq!(pool.release(values[0]), Ok(()));
    assert_eq!(pool.release(values[1]), Ok(()));
    pool.clear();

    assert_eq!(*destroyed.lock().unwrap(), vec![0, 1]);
    assert_eq!(counts(&pool), (1, 1, 0));
    assert_eq!(pool.release(values[2]), Ok(()));
    assert_eq!(pool.get(), 2);
    assert_eq!(pool.get(), 3);
    assert_eq!(made.load(Ordering::Relaxed), 4);
}

#[test]
fn dropping_the_pool_destroys_the_released_values() {
    let (destroyed, on_destroy) = recorder();
    let (pool, _) = numbered(4);
    let mut pool = pool.with_on_destroy(on_destroy);

    let (kept, out) = (pool.get(), pool.get());
    assert_eq!(pool.release(kept), Ok(()));
    drop(pool);

    assert_eq!(*destroyed.lock().unwrap(), vec![kept]);
    assert_eq!(out, 1);
}

#[test]
fn debug_shows_the_counts_and_the_max_size() {
    let (mut pool, _) = numbered(3);
    let value = pool.get();
    let _out = pool.get();
    assert_eq!(pool.release(value), Ok(()));

    assert_eq!(
        format!("{pool:?}"),
        "ObjectPool { count_active: 1, count_inactive: 1, max_size: 3, .. }"
    );
}
