use super::*;
use std::fs;
use std::sync::{Arc, mpsc};
use std::task::Wake;
use std::time::Duration;

struct Told(mpsc::Sender<()>);

impl Wake for Told {
    fn wake(self: Arc<Self>) {
        let _ = self.0.send(());
    }
}

fn make_temp_dir() -> crate::test_dir::TestDir {
    crate::test_dir::TestDir::new("acacia-watcher-test-")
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
    assert_eq!(fs::read(&new_file).expect("read created file"), b"new file content");
    drop(watcher);
}

#[test]
fn watcher_detects_file_modify() {
    let watch_dir = make_temp_dir();

    let watcher = AssetWatcher::new(&watch_dir).expect("create watcher");

    let file = watch_dir.join("existing.txt");
    fs::write(&file, b"initial content").expect("write initial");
    let expected = canon(&file);
    wait_for_change(&watcher, &expected);
    assert_eq!(fs::read(&file).expect("read initial file"), b"initial content");

    fs::write(&file, b"modified content").expect("modify file");

    wait_for_change(&watcher, &expected);
    assert_eq!(fs::read(&file).expect("read modified file"), b"modified content");
    drop(watcher);
}

#[test]
fn watcher_wakes_its_waker_for_a_change_nobody_drained() {
    let watch_dir = make_temp_dir();

    let watcher = AssetWatcher::new(&watch_dir).expect("create watcher");
    let (sender, wakes) = mpsc::channel();
    watcher.set_waker(Waker::from(Arc::new(Told(sender))));

    let new_file = watch_dir.join("created.txt");
    fs::write(&new_file, b"new file content").expect("write file");
    let expected = canon(&new_file);
    loop {
        wakes
            .recv_timeout(Duration::from_secs(5))
            .expect("no wake for the change");
        let batches = watcher.drain();
        assert!(!batches.is_empty(), "a wake with nothing to drain");
        let found = batches
            .into_iter()
            .flat_map(|batch| batch.expect("watcher error"))
            .any(|event| event.paths.iter().any(|path| canon(path) == expected));
        if found {
            break;
        }
    }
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
        assert!(std::time::Instant::now() < deadline, "event missing for {expected:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}
