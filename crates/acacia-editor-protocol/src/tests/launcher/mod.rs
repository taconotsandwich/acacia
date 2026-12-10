use std::fs;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use super::*;

#[test]
fn try_acquire_lock_is_exclusive_until_dropped() {
    let temp = tempfile::tempdir().unwrap();
    let lock_path = temp.path().join("state").join(LAUNCHER_LOCK_FILE);

    let first = try_acquire_lock(&lock_path).unwrap();
    assert!(first.is_some());
    assert!(try_acquire_lock(&lock_path).unwrap().is_none());

    drop(first);
    assert!(try_acquire_lock(&lock_path).unwrap().is_some());
}

#[cfg(unix)]
#[test]
fn control_socket_receives_focus_and_cleans_up_on_drop() {
    let temp = tempfile::tempdir().unwrap();
    let socket_path = temp.path().join(LAUNCHER_SOCKET_FILE);

    assert!(!send_focus(&socket_path).unwrap());

    // A stale file on disk returns false and is replaced when binding.
    fs::write(&socket_path, b"stale").unwrap();
    assert!(!send_focus(&socket_path).unwrap());

    let focus_count = Arc::new(AtomicUsize::new(0));
    let focus_count_cb = Arc::clone(&focus_count);
    let guard = LauncherControlGuard::bind(
        socket_path.clone(),
        Arc::new(move || {
            focus_count_cb.fetch_add(1, Ordering::Relaxed);
        }),
    )
    .unwrap();

    assert!(send_focus(&socket_path).unwrap());
    assert!(send_focus(&socket_path).unwrap());
    assert_eq!(focus_count.load(Ordering::Relaxed), 2);

    drop(guard);
    assert!(!socket_path.exists());
    assert!(!send_focus(&socket_path).unwrap());
}
