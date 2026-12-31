use super::*;
use acacia_fs::watch::{
    DebouncedEvent,
    notify::{
        Event,
        event::{CreateKind, Flag, ModifyKind, RemoveKind, RenameMode},
    },
};

#[test]
fn watch_tracks_multiple_plugins_in_same_directory() {
    let dir = tempfile::tempdir().expect("tempdir should be created");
    let root = dir.path().canonicalize().unwrap();
    let first = root.join("libfirst.so");
    let second = root.join("libsecond.so");
    std::fs::write(&first, b"first").expect("first fixture should be written");
    std::fs::write(&second, b"second").expect("second fixture should be written");

    let mut watcher = LibWatcher::new().expect("watcher should be created");
    watcher.watch("first", &first).expect("first plugin should be watched");
    watcher
        .watch("second", &second)
        .expect("second plugin should be watched");

    assert_eq!(watcher.tracked.len(), 2);
    assert_eq!(watcher.watched_dirs.len(), 1);
    assert_eq!(watcher.tracked.get(&first).map(String::as_str), Some("first"));
    assert_eq!(watcher.tracked.get(&second).map(String::as_str), Some("second"));

    watcher.unwatch("first").unwrap();
    assert_eq!(watcher.tracked.len(), 1);
    assert!(watcher.watched_dirs.contains(&root));
    assert_eq!(watcher.tracked.get(&second).map(String::as_str), Some("second"));

    std::fs::write(&second, b"second save").unwrap();
    let events = wait_for_changes(&mut watcher);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].name, "second");

    watcher.unwatch("second").unwrap();
    assert!(watcher.tracked.is_empty());
    assert!(watcher.watched_dirs.is_empty());
}

fn fixture() -> (tempfile::TempDir, PathBuf, LibWatcher) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().canonicalize().unwrap().join("libplugin.so");
    std::fs::write(&path, b"original").unwrap();
    let mut watcher = LibWatcher::new().unwrap();
    watcher.watch("plugin", &path).unwrap();
    (dir, path, watcher)
}

fn batch(kind: EventKind, paths: &[&Path]) -> WatchBatch {
    let mut event = Event::new(kind);
    event.paths = paths.iter().map(|path| path.to_path_buf()).collect();
    Ok(vec![DebouncedEvent::new(event, Instant::now())])
}

fn changed(path: &Path) -> WatchBatch {
    batch(EventKind::Modify(ModifyKind::Any), &[path])
}

fn wait_for_changes(watcher: &mut LibWatcher) -> Vec<WatchEvent> {
    let deadline = Instant::now() + Duration::from_secs(5);
    loop {
        let events = watcher.poll().expect("native watcher failed");
        if !events.is_empty() {
            return events;
        }
        assert!(Instant::now() < deadline, "plugin change did not arrive");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn already_quiet_saves_are_not_suppressed_by_a_second_cooldown() {
    let (_dir, path, mut watcher) = fixture();
    let now = Instant::now();
    for offset in [0, 1, 2] {
        std::fs::write(&path, format!("save {offset}")).unwrap();
        let events = watcher
            .poll_batches(vec![changed(&path)], now + Duration::from_millis(offset))
            .unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].name, "plugin");
        assert_eq!(events[0].path, path);
    }
    assert_eq!(std::fs::read(&path).unwrap(), b"save 2");
}

#[test]
fn native_save_burst_delivers_the_final_write_after_quiet() {
    let (_dir, path, mut watcher) = fixture();
    for contents in ["first", "second", "final"] {
        std::fs::write(&path, contents).unwrap();
        std::thread::sleep(Duration::from_millis(60));
        assert!(watcher.poll().unwrap().is_empty());
    }
    let events = wait_for_changes(&mut watcher);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].path, path);
    assert_eq!(std::fs::read(&events[0].path).unwrap(), b"final");
}

#[test]
fn native_rename_replacement_delivers_the_tracked_destination() {
    let (_dir, path, mut watcher) = fixture();
    let temporary = path.with_extension("temporary");
    std::fs::write(&temporary, b"replacement").unwrap();
    std::fs::rename(&temporary, &path).unwrap();
    let events = wait_for_changes(&mut watcher);
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].name, "plugin");
    assert_eq!(events[0].path, path);
    assert_eq!(std::fs::read(&events[0].path).unwrap(), b"replacement");
}

#[test]
fn rename_paths_match_exactly_and_duplicate_changes_emit_once() {
    let (_dir, path, mut watcher) = fixture();
    let temporary = path.with_extension("temporary");
    let same_name_elsewhere = path.parent().unwrap().join("other/libplugin.so");
    let events = watcher
        .poll_batches(
            vec![
                batch(EventKind::Create(CreateKind::File), &[&same_name_elsewhere]),
                batch(
                    EventKind::Modify(ModifyKind::Name(RenameMode::Both)),
                    &[&temporary, &path],
                ),
                changed(&path),
            ],
            Instant::now(),
        )
        .unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].path, path);
}

#[test]
fn errors_preserve_changes_from_batches_on_either_side() {
    for error_first in [true, false] {
        let (_dir, path, mut watcher) = fixture();
        let now = Instant::now();
        let mut batches = vec![changed(&path), Err(vec![notify::Error::generic("lost events")])];
        if error_first {
            batches.reverse();
        }
        let errors = watcher.poll_batches(batches, now).unwrap_err();
        assert!(matches!(
            &errors[0].kind,
            notify::ErrorKind::Generic(message) if message == "lost events"
        ));
        assert!(watcher.pending.contains_key(&path));
        assert_eq!(watcher.rescan_at, Some(now + RETRY_INTERVAL));
        let events = watcher.poll_batches(Vec::new(), now).unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(events[0].path, path);
    }
}

#[test]
fn invalid_plugin_file_surfaces_errors_without_discarding_other_changes() {
    let (_dir, path, mut watcher) = fixture();
    let other = path.with_file_name("libother.so");
    std::fs::write(&other, b"other").unwrap();
    watcher.watch("other", &other).unwrap();
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    let now = Instant::now();
    let errors = watcher
        .poll_batches(vec![changed(&path), changed(&other)], now)
        .unwrap_err();
    assert_eq!(errors.len(), 1);
    assert_eq!(errors[0].paths.as_slice(), core::slice::from_ref(&path));
    assert!(watcher.pending.contains_key(&other));
    let events = watcher.poll_batches(Vec::new(), now).unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].path, other);
    std::fs::remove_dir(&path).unwrap();
    std::fs::write(&path, b"recovered").unwrap();
    let events = watcher.poll_batches(Vec::new(), now + RETRY_INTERVAL).unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].path, path);
}

#[test]
fn pathless_rescan_recovers_a_lost_write_and_repairs_registration() {
    let (_dir, path, mut watcher) = fixture();
    let now = Instant::now();
    watcher.watcher.unwatch(path.parent().unwrap()).unwrap();
    std::fs::write(&path, b"lost write").unwrap();
    let mut event = Event::new(EventKind::Other);
    event.attrs.set_flag(Flag::Rescan);
    assert!(
        watcher
            .poll_batches(vec![Ok(vec![DebouncedEvent::new(event, now)])], now)
            .unwrap()
            .is_empty()
    );
    let events = watcher.poll_batches(Vec::new(), now + RETRY_INTERVAL).unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].path, path);
    assert_eq!(std::fs::read(&path).unwrap(), b"lost write");
    assert!(watcher.rescan_at.is_none());

    std::fs::write(&path, b"after repair").unwrap();
    assert_eq!(wait_for_changes(&mut watcher)[0].path, path);
}

#[test]
fn missing_plugin_retries_without_emitting_an_unload_or_needing_an_event() {
    let (_dir, path, mut watcher) = fixture();
    let now = Instant::now();
    std::fs::remove_file(&path).unwrap();
    assert!(
        watcher
            .poll_batches(vec![batch(EventKind::Remove(RemoveKind::File), &[&path])], now)
            .unwrap()
            .is_empty()
    );
    assert!(watcher.tracked.contains_key(&path));
    assert!(watcher.pending.contains_key(&path));
    std::fs::write(&path, b"returned without a notification").unwrap();
    assert!(watcher.poll_batches(Vec::new(), now).unwrap().is_empty());
    let events = watcher.poll_batches(Vec::new(), now + RETRY_INTERVAL).unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].path, path);
}

#[test]
fn rescan_retries_registration_when_a_parent_directory_returns() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap().join("output");
    std::fs::create_dir(&root).unwrap();
    let path = root.join("libplugin.so");
    std::fs::write(&path, b"original").unwrap();
    let mut watcher = LibWatcher::new().unwrap();
    watcher.watch("plugin", &path).unwrap();
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_dir(&root).unwrap();
    let now = Instant::now();
    watcher.request_rescan_at(now);
    assert!(watcher.poll_batches(Vec::new(), now + RETRY_INTERVAL).is_err());
    assert_eq!(watcher.rescan_at, Some(now + RETRY_INTERVAL * 2));
    assert!(watcher.pending.contains_key(&path));
    std::fs::create_dir(&root).unwrap();
    std::fs::write(&path, b"recreated").unwrap();
    let events = watcher.poll_batches(Vec::new(), now + RETRY_INTERVAL * 2).unwrap();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].path, path);
    assert!(watcher.rescan_at.is_none());
    std::fs::write(&path, b"watched again").unwrap();
    assert_eq!(wait_for_changes(&mut watcher)[0].path, path);
}

// Windows' watcher only queues an unwatch for its thread and never reports one
// failing, so there is no failure to provoke there.
#[cfg(not(windows))]
#[test]
fn unwatch_failure_is_returned_and_tracking_survives_until_repaired() {
    let (_dir, path, mut watcher) = fixture();
    watcher.watcher.unwatch(path.parent().unwrap()).unwrap();
    assert!(watcher.unwatch("plugin").is_err());
    assert!(watcher.tracked.contains_key(&path));
    assert!(watcher.watched_dirs.contains(path.parent().unwrap()));
    let retry_at = watcher.rescan_at.unwrap();
    watcher.poll_batches(Vec::new(), retry_at).unwrap();
    watcher.unwatch("plugin").unwrap();
    assert!(watcher.tracked.is_empty());
    assert!(watcher.watched_dirs.is_empty());
    assert!(watcher.pending.is_empty());
}

#[test]
fn unwatch_discards_pending_retries_without_resurrecting_the_plugin() {
    let (_dir, path, mut watcher) = fixture();
    let now = Instant::now();
    watcher.request_rescan_at(now);
    watcher.unwatch("plugin").unwrap();
    assert!(
        watcher
            .poll_batches(Vec::new(), now + RETRY_INTERVAL)
            .unwrap()
            .is_empty()
    );
    assert!(!watcher.tracked.contains_key(&path));
    assert!(watcher.pending.is_empty());
}

/// Make a lookup below `folder` fail with something other than "not found".
#[cfg(not(windows))]
fn make_unresolvable(folder: &std::path::Path) {
    std::fs::write(folder, b"not a directory").unwrap();
}

/// Make a lookup below `folder` fail with something other than "not found": Windows says "not
/// found" below a file, so the folder is a junction to itself.
#[cfg(windows)]
fn make_unresolvable(folder: &std::path::Path) {
    let output = std::process::Command::new("cmd")
        .args(["/c", "mklink", "/J"])
        .args([folder, folder])
        .output()
        .unwrap();
    assert!(output.status.success(), "{}", String::from_utf8_lossy(&output.stderr));
}

#[test]
fn non_not_found_metadata_errors_are_surfaced_without_dropping_watch() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().canonicalize().unwrap().join("parent");
    std::fs::create_dir(&root).unwrap();
    let path = root.join("libplugin.so");
    std::fs::write(&path, b"original").unwrap();
    let mut watcher = LibWatcher::new().unwrap();
    watcher.watch("plugin", &path).unwrap();
    std::fs::remove_file(&path).unwrap();
    std::fs::remove_dir(&root).unwrap();
    make_unresolvable(&dir.path().join("parent"));

    assert!(std::fs::metadata(&path).is_err_and(|error| error.kind() != std::io::ErrorKind::NotFound));
    let now = Instant::now();
    let errors = watcher
        .poll_batches(vec![batch(EventKind::Modify(ModifyKind::Any), &[&path])], now)
        .expect_err("non-NotFound metadata error must be reported");
    assert_eq!(errors.len(), 1);
    assert!(watcher.tracked.contains_key(&path));
}
