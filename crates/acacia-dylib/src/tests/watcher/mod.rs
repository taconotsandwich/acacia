use super::*;

#[test]
fn watch_tracks_multiple_plugins_in_same_directory() {
    let dir = tempfile::tempdir().expect("tempdir should be created");
    let first = dir.path().join("libfirst.so");
    let second = dir.path().join("libsecond.so");
    std::fs::write(&first, b"first").expect("first fixture should be written");
    std::fs::write(&second, b"second").expect("second fixture should be written");

    let mut watcher = LibWatcher::new().expect("watcher should be created");
    watcher
        .watch("first", &first)
        .expect("first plugin should be watched");
    watcher
        .watch("second", &second)
        .expect("second plugin should be watched");

    assert_eq!(watcher.tracked.len(), 2);
    assert_eq!(watcher.watched_dirs.len(), 1);
    assert_eq!(
        watcher.tracked.get(&first).map(String::as_str),
        Some("first")
    );
    assert_eq!(
        watcher.tracked.get(&second).map(String::as_str),
        Some("second")
    );

    watcher.unwatch("first");
    assert_eq!(watcher.tracked.len(), 1);
    assert!(watcher.watched_dirs.contains(dir.path()));
    assert_eq!(
        watcher.tracked.get(&second).map(String::as_str),
        Some("second")
    );

    watcher.unwatch("second");
    assert!(watcher.tracked.is_empty());
    assert!(watcher.watched_dirs.is_empty());
}
