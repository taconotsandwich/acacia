use super::sync::{Mutex, Once, RwLock};

const THREADS: usize = 4;
const ROUNDS: usize = 20_000;

#[test]
fn once_initializes_once_and_returns_the_same_reference() {
    let once = Once::new();
    let first = once.get_or_init(|| 17);
    let second = once.get_or_init(|| 29);

    assert_eq!(*first, 17);
    assert!(core::ptr::eq(first, second));
    assert!(core::ptr::eq(
        first,
        once.get().expect("once is initialized")
    ));
}

#[test]
fn a_mutex_refuses_a_second_holder_until_the_first_releases() {
    let mutex = Mutex::new(5);

    let held = mutex.lock();
    assert!(mutex.is_locked());
    assert!(mutex.try_lock().is_none());
    drop(held);

    assert!(!mutex.is_locked());
    assert_eq!(*mutex.try_lock().expect("the mutex is free"), 5);
}

#[test]
fn a_rwlock_shares_readers_and_excludes_a_writer() {
    let lock = RwLock::new(5);

    let first = lock.read();
    let second = lock.try_read().expect("readers share the lock");
    assert!(lock.is_locked());
    assert!(!lock.is_locked_exclusive());
    assert!(lock.try_write().is_none());
    drop(first);
    assert!(lock.try_write().is_none());
    drop(second);
    assert!(!lock.is_locked());

    let writer = lock.write();
    assert!(lock.is_locked_exclusive());
    assert!(lock.try_read().is_none());
    assert!(lock.try_write().is_none());
    drop(writer);

    assert!(!lock.is_locked());
    assert_eq!(*lock.try_read().expect("the lock is free"), 5);
}

#[test]
fn a_contended_mutex_loses_no_increment() {
    let counter = Mutex::new(0);

    std::thread::scope(|scope| {
        for _ in 0..THREADS {
            scope.spawn(|| {
                for _ in 0..ROUNDS {
                    *counter.lock() += 1;
                }
            });
        }
    });

    assert_eq!(counter.into_inner(), THREADS * ROUNDS);
}

#[test]
fn contended_readers_never_see_a_half_finished_write() {
    let pair = RwLock::new((0, 0));

    std::thread::scope(|scope| {
        for _ in 0..THREADS {
            scope.spawn(|| {
                for _ in 0..ROUNDS {
                    let guard = pair.read();
                    assert_eq!(guard.0, guard.1);
                }
            });
            scope.spawn(|| {
                for _ in 0..ROUNDS {
                    let mut guard = pair.write();
                    guard.0 += 1;
                    guard.1 += 1;
                }
            });
        }
    });

    assert_eq!(pair.into_inner(), (THREADS * ROUNDS, THREADS * ROUNDS));
}
