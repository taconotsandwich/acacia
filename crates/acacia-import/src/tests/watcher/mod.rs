use super::*;
use std::fs;
use std::time::Duration;

fn make_temp_dir() -> PathBuf {
    let id = acacia_core::AssetId::new();
    let dir = std::env::temp_dir().join(format!("acacia-watcher-test-{}", id));
    fs::create_dir_all(&dir).expect("create temp dir");
    // Canonicalize to resolve symlinks (e.g. /var -> /private/var on macOS).
    fs::canonicalize(&dir).unwrap_or(dir)
}

fn canon(p: &PathBuf) -> PathBuf {
    fs::canonicalize(p).unwrap_or_else(|_| p.clone())
}

#[test]
fn watcher_detects_file_create() {
    let watch_dir = make_temp_dir();

    let watcher = AssetWatcher::new(&watch_dir).expect("create watcher");

    let new_file = watch_dir.join("created.txt");
    fs::write(&new_file, b"new file content").expect("write file");

    let expected = canon(&new_file);
    wait_for_change(&watcher, &expected);
    assert_eq!(
        fs::read(&new_file).expect("read created file"),
        b"new file content"
    );
    drop(watcher);
    fs::remove_dir_all(&watch_dir).ok();
}

#[test]
fn watcher_detects_file_modify() {
    let watch_dir = make_temp_dir();

    let watcher = AssetWatcher::new(&watch_dir).expect("create watcher");

    let file = watch_dir.join("existing.txt");
    fs::write(&file, b"initial content").expect("write initial");
    let expected = canon(&file);
    wait_for_change(&watcher, &expected);
    assert_eq!(
        fs::read(&file).expect("read initial file"),
        b"initial content"
    );

    fs::write(&file, b"modified content").expect("modify file");

    wait_for_change(&watcher, &expected);
    assert_eq!(
        fs::read(&file).expect("read modified file"),
        b"modified content"
    );
    drop(watcher);
    fs::remove_dir_all(&watch_dir).ok();
}

fn wait_for_change(watcher: &AssetWatcher, expected: &PathBuf) {
    let deadline = std::time::Instant::now() + Duration::from_secs(5);
    loop {
        for event in watcher
            .drain()
            .into_iter()
            .flat_map(|batch| batch.expect("watcher error"))
        {
            let matches_kind = matches!(
                event.kind,
                watch_notify::EventKind::Create(_) | watch_notify::EventKind::Modify(_)
            );
            if matches_kind && event.paths.iter().any(|path| canon(path) == *expected) {
                return;
            }
        }
        assert!(
            std::time::Instant::now() < deadline,
            "event missing for {expected:?}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}
